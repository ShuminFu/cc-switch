import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  getSyncEncryptionStatus: vi.fn(),
  setSyncPassphrase: vi.fn(),
  clearSyncPassphrase: vi.fn(),
  listRemoteSnapshots: vi.fn(),
  restoreRemoteSnapshot: vi.fn(),
}));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));

vi.mock("@/lib/api/settings", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api/settings")>();
  return { ...actual, settingsApi: { ...actual.settingsApi, ...api } };
});
vi.mock("sonner", () => ({ toast: toastMock }));

import {
  RemoteSnapshotsPanel,
  SyncEncryptionPanel,
  passphraseError,
  syncEncryptionState,
} from "@/components/settings/SyncSecurityPanels";
import { backendErrorText } from "@/utils/errorUtils";

const t = (key: string) => `t:${key}`;

function wrap(node: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{node}</QueryClientProvider>,
  );
}

const snapshot = (encrypted: boolean) => ({
  snapshotId: "s1",
  createdAt: "2026-11-01T10:00:00Z",
  deviceName: "laptop",
  encrypted,
});

beforeEach(() => {
  vi.clearAllMocks();
  api.getSyncEncryptionStatus.mockResolvedValue({
    enabled: false,
    backend: "keychain",
  });
  api.listRemoteSnapshots.mockResolvedValue([]);
});

describe("sync encryption helpers (CCS-301)", () => {
  it("derives the badge state", () => {
    expect(syncEncryptionState(true, snapshot(false))).toBe("encrypted");
    expect(syncEncryptionState(false, snapshot(true))).toBe(
      "passphraseMissing",
    );
    expect(syncEncryptionState(false, undefined)).toBe("plain");
  });

  it("validates length and confirmation", () => {
    expect(passphraseError("short", "short")).toBe(
      "settings.syncEncryption.errors.tooShort",
    );
    expect(passphraseError("long enough", "long enougH")).toBe(
      "settings.syncEncryption.errors.mismatch",
    );
    expect(passphraseError("long enough", "long enough")).toBeNull();
  });

  it("maps the sync error codes to friendly messages", () => {
    expect(
      backendErrorText(
        "[sync.wrong_passphrase] 口令错误 (wrong passphrase)",
        t,
      ),
    ).toBe("t:settings.syncEncryption.errors.wrongPassphrase");
    expect(backendErrorText("[sync.passphrase_required] x", t)).toBe(
      "t:settings.syncEncryption.errors.passphraseRequired",
    );
    expect(backendErrorText("[sync.decrypt_failed] x", t)).toBe(
      "t:settings.syncEncryption.errors.decryptFailed",
    );
    expect(backendErrorText("[sync.other] plain text", t)).toBe("plain text");
  });
});

describe("SyncEncryptionPanel", () => {
  it("flags an encrypted remote without a local passphrase", async () => {
    api.listRemoteSnapshots.mockResolvedValue([snapshot(true)]);
    wrap(<SyncEncryptionPanel target="webdav" canQueryRemote />);
    await waitFor(() =>
      expect(screen.getByTestId("sync-encryption-state")).toHaveTextContent(
        "settings.syncEncryption.state.passphraseMissing",
      ),
    );
    expect(api.listRemoteSnapshots).toHaveBeenCalledWith("webdav");
  });

  it("saves a confirmed passphrase", async () => {
    api.setSyncPassphrase.mockResolvedValue({
      enabled: true,
      backend: "keychain",
    });
    wrap(<SyncEncryptionPanel target="s3" canQueryRemote={false} />);
    const enable = await screen.findByRole("button", {
      name: "settings.syncEncryption.enable",
    });
    fireEvent.change(document.getElementById("sync-passphrase-s3")!, {
      target: { value: "correct horse" },
    });
    fireEvent.change(document.getElementById("sync-passphrase-confirm-s3")!, {
      target: { value: "correct hors" },
    });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "settings.syncEncryption.errors.mismatch",
    );
    expect(enable).toBeDisabled();
    fireEvent.change(document.getElementById("sync-passphrase-confirm-s3")!, {
      target: { value: "correct horse" },
    });
    fireEvent.click(enable);
    await waitFor(() =>
      expect(api.setSyncPassphrase).toHaveBeenCalledWith("correct horse"),
    );
    expect(api.listRemoteSnapshots).not.toHaveBeenCalled();
  });

  it("shows the wrong-passphrase message when the backend rejects it", async () => {
    api.setSyncPassphrase.mockRejectedValue("[sync.wrong_passphrase] x (y)");
    wrap(<SyncEncryptionPanel target="webdav" canQueryRemote={false} />);
    const enable = await screen.findByRole("button", {
      name: "settings.syncEncryption.enable",
    });
    for (const id of [
      "sync-passphrase-webdav",
      "sync-passphrase-confirm-webdav",
    ]) {
      fireEvent.change(document.getElementById(id)!, {
        target: { value: "correct horse" },
      });
    }
    fireEvent.click(enable);
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.syncEncryption.errors.wrongPassphrase",
      ),
    );
  });
});

describe("RemoteSnapshotsPanel (CCS-302)", () => {
  it("lists snapshots and restores one after confirmation", async () => {
    api.listRemoteSnapshots.mockResolvedValue([snapshot(false)]);
    api.restoreRemoteSnapshot.mockResolvedValue({ status: "ok" });
    wrap(<RemoteSnapshotsPanel target="s3" canQueryRemote />);
    expect(await screen.findByText("laptop")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.remoteSnapshots.restore" }),
    );
    expect(api.restoreRemoteSnapshot).not.toHaveBeenCalled();
    const buttons = await screen.findAllByRole("button", {
      name: "settings.remoteSnapshots.restore",
    });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() =>
      expect(api.restoreRemoteSnapshot).toHaveBeenCalledWith("s3", "s1"),
    );
  });

  it("asks to save the settings before listing", () => {
    wrap(<RemoteSnapshotsPanel target="webdav" canQueryRemote={false} />);
    expect(
      screen.getByText("settings.remoteSnapshots.saveFirst"),
    ).toBeInTheDocument();
    expect(api.listRemoteSnapshots).not.toHaveBeenCalled();
  });
});
