import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { WebdavSyncSection } from "@/components/settings/WebdavSyncSection";
import type { WebDavSyncSettings } from "@/types";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, ...props }: any) => (
    <button {...props}>{children}</button>
  ),
}));

vi.mock("@/components/ui/input", () => ({
  Input: (props: any) => <input {...props} />,
}));

vi.mock("@/components/ui/switch", () => ({
  Switch: ({ checked, onCheckedChange, ...props }: any) => (
    <button
      role="switch"
      aria-checked={checked}
      onClick={() => onCheckedChange?.(!checked)}
      {...props}
    />
  ),
}));

vi.mock("@/components/ui/select", () => ({
  Select: ({ value, onValueChange, children }: any) => (
    <select
      data-testid="webdav-preset-select"
      value={value}
      onChange={(event) => onValueChange?.(event.target.value)}
    >
      {children}
    </select>
  ),
  SelectTrigger: ({ children }: any) => <>{children}</>,
  SelectValue: () => null,
  SelectContent: ({ children }: any) => <>{children}</>,
  SelectItem: ({ value, children }: any) => (
    <option value={value}>{children}</option>
  ),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
}));

const { settingsApiMock } = vi.hoisted(() => ({
  settingsApiMock: {
    webdavTestConnection: vi.fn(),
    webdavSyncSaveSettings: vi.fn(),
    webdavSyncFetchRemoteInfo: vi.fn(),
    webdavSyncUpload: vi.fn(),
    webdavSyncDownload: vi.fn(),
    getSecretStorageBackend: vi.fn(),
    setSyncPassphrase: vi.fn(),
  },
}));

vi.mock("@/lib/api", () => ({
  settingsApi: settingsApiMock,
}));

const baseConfig: WebDavSyncSettings = {
  enabled: true,
  baseUrl: "https://dav.example.com/dav/",
  username: "alice",
  password: "secret",
  remoteRoot: "cc-switch-sync",
  profile: "default",
  autoSync: false,
  status: {},
};

function renderSection(config?: WebDavSyncSettings) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });
  const view = render(
    <QueryClientProvider client={client}>
      <WebdavSyncSection config={config} />
    </QueryClientProvider>,
  );
  return { ...view, client };
}

describe("WebdavSyncSection", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    toastWarningMock.mockReset();
    toastInfoMock.mockReset();
    settingsApiMock.webdavTestConnection.mockReset();
    settingsApiMock.webdavSyncSaveSettings.mockReset();
    settingsApiMock.webdavSyncFetchRemoteInfo.mockReset();
    settingsApiMock.webdavSyncUpload.mockReset();
    settingsApiMock.webdavSyncDownload.mockReset();

    settingsApiMock.webdavSyncSaveSettings.mockResolvedValue({ success: true });
    settingsApiMock.getSecretStorageBackend.mockResolvedValue("keychain");
    settingsApiMock.webdavTestConnection.mockResolvedValue({
      success: true,
      message: "ok",
    });
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValue({
      deviceName: "My MacBook",
      createdAt: "2026-02-01T10:00:00Z",
      snapshotId: "snapshot-1",
      version: 2,
      compatible: true,
      artifacts: ["db.sql", "skills.zip"],
    });
    settingsApiMock.webdavSyncUpload.mockResolvedValue({ status: "uploaded" });
    settingsApiMock.webdavSyncDownload.mockResolvedValue({
      status: "downloaded",
    });
  });

  it("shows auto sync error callout when last auto sync failed", () => {
    renderSection({
      ...baseConfig,
      status: {
        lastError: "network timeout",
        lastErrorSource: "auto",
      },
    });

    expect(
      screen.getByText("settings.webdavSync.autoSyncLastErrorTitle"),
    ).toBeInTheDocument();
    expect(screen.getByText("network timeout")).toBeInTheDocument();
  });

  it("does not show auto sync error callout for manual sync errors", () => {
    renderSection({
      ...baseConfig,
      status: {
        lastError: "manual upload failed",
        lastErrorSource: "manual",
      },
    });

    expect(
      screen.queryByText("settings.webdavSync.autoSyncLastErrorTitle"),
    ).not.toBeInTheDocument();
  });

  it("does not show auto sync error callout when source is missing", () => {
    renderSection({
      ...baseConfig,
      autoSync: true,
      status: {
        lastError: "legacy error without source",
      },
    });

    expect(
      screen.queryByText("settings.webdavSync.autoSyncLastErrorTitle"),
    ).not.toBeInTheDocument();
  });

  it("shows validation error when saving without base url", async () => {
    renderSection({ ...baseConfig, baseUrl: "" });

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    expect(toastErrorMock).toHaveBeenCalledWith(
      "settings.webdavSync.missingUrl",
    );
    expect(settingsApiMock.webdavSyncSaveSettings).not.toHaveBeenCalled();
  });

  // CCS-914: a new remote asks for a passphrase, with an explicit opt-out.
  it("asks a new remote for a passphrase and saves it encrypted", async () => {
    settingsApiMock.webdavSyncSaveSettings
      .mockRejectedValueOnce(
        "[sync.e2e_passphrase_required] 需要密码 (New sync remotes use end-to-end encryption by default)",
      )
      .mockResolvedValueOnce({ success: true });
    settingsApiMock.setSyncPassphrase.mockResolvedValue({
      enabled: true,
      backend: "file",
    });
    renderSection(baseConfig);
    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );
    await screen.findByText("settings.syncEncryption.newRemote.title");
    expect(toastErrorMock).not.toHaveBeenCalled();

    fireEvent.change(document.getElementById("new-remote-passphrase")!, {
      target: { value: "correct horse" },
    });
    fireEvent.change(
      document.getElementById("new-remote-passphrase-confirm")!,
      { target: { value: "correct horse" } },
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.syncEncryption.newRemote.encrypt",
      }),
    );
    await waitFor(() =>
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(2),
    );
    expect(settingsApiMock.setSyncPassphrase).toHaveBeenCalledWith(
      "correct horse",
    );
    expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenLastCalledWith(
      expect.anything(),
      false,
      false,
    );
  });

  it("saves a new remote unencrypted only through the explicit opt-out", async () => {
    settingsApiMock.webdavSyncSaveSettings
      .mockRejectedValueOnce(
        "[sync.e2e_passphrase_required] 需要密码 (New sync remotes use end-to-end encryption by default)",
      )
      .mockResolvedValueOnce({ success: true });
    renderSection(baseConfig);
    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: "settings.syncEncryption.newRemote.optOut",
      }),
    );
    await waitFor(() =>
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenLastCalledWith(
        expect.anything(),
        false,
        true,
      ),
    );
    expect(settingsApiMock.setSyncPassphrase).not.toHaveBeenCalled();
  });

  it("saves settings and auto tests connection", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });
    expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledWith(
      expect.objectContaining({
        baseUrl: "https://dav.example.com/dav/",
        username: "alice",
        password: "",
        autoSync: false,
      }),
      false,
      false,
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavTestConnection).toHaveBeenCalledWith(
        expect.objectContaining({
          baseUrl: "https://dav.example.com/dav/",
        }),
        true,
      );
    });
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.webdavSync.saveAndTestSuccess",
      ),
    );
  });

  it("preserves password only for the single post-save refresh", async () => {
    const view = renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("secret");

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("");
  });

  it("does not preserve password after a later external config refresh", async () => {
    const view = renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("secret");

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection
          config={{ ...baseConfig, username: "bob", password: "" }}
        />
      </QueryClientProvider>,
    );

    expect(
      (
        screen.getByPlaceholderText(
          "settings.webdavSync.passwordPlaceholder",
        ) as HTMLInputElement
      ).value,
    ).toBe("");
  });

  it("does not submit a preserved password again when testing without touching it", async () => {
    const view = renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledTimes(1);
    });

    view.rerender(
      <QueryClientProvider client={view.client}>
        <WebdavSyncSection config={{ ...baseConfig, password: "" }} />
      </QueryClientProvider>,
    );

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.test" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavTestConnection).toHaveBeenLastCalledWith(
        expect.objectContaining({
          password: "",
        }),
        true,
      );
    });
  });

  it("saves auto sync as true after toggle", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("switch", { name: "settings.webdavSync.autoSync" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "confirm.autoSync.confirm" }),
    );
    await waitFor(() => {
      expect(
        screen.getByRole("switch", { name: "settings.webdavSync.autoSync" }),
      ).toHaveAttribute("aria-checked", "true");
    });
    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.save" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncSaveSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          autoSync: true,
        }),
        false,
        false,
      );
    });
  });

  it("blocks upload when there are unsaved changes", async () => {
    renderSection(baseConfig);

    fireEvent.change(
      screen.getByPlaceholderText("settings.webdavSync.usernamePlaceholder"),
      { target: { value: "bob" } },
    );
    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    );

    expect(toastErrorMock).toHaveBeenCalledWith(
      "settings.webdavSync.unsavedChanges",
    );
    expect(settingsApiMock.webdavSyncFetchRemoteInfo).not.toHaveBeenCalled();
  });

  it("disables sync buttons until config is saved", () => {
    renderSection(undefined);

    const uploadButton = screen.getByRole("button", {
      name: "settings.webdavSync.upload",
    });
    const downloadButton = screen.getByRole("button", {
      name: "settings.webdavSync.download",
    });

    expect(uploadButton).toBeDisabled();
    expect(downloadButton).toBeDisabled();
    expect(settingsApiMock.webdavSyncFetchRemoteInfo).not.toHaveBeenCalled();
  });

  it("fetches remote info and uploads after confirmation", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmUpload.confirm",
      }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledTimes(1);
    });
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.webdavSync.uploadSuccess",
      ),
    );
  });

  it("blocks upload confirmation if form changes after dialog opens", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.change(screen.getByPlaceholderText("cc-switch-sync"), {
      target: { value: "new-root" },
    });
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmUpload.confirm",
      }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.unsavedChanges",
      );
    });
    expect(settingsApiMock.webdavSyncUpload).not.toHaveBeenCalled();
  });

  it("fetches remote info and downloads after confirmation", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    );

    await waitFor(() => {
      expect(settingsApiMock.webdavSyncDownload).toHaveBeenCalledTimes(1);
    });
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.webdavSync.downloadSuccess",
      ),
    );
  });

  it("blocks download confirmation if form changes after dialog opens", async () => {
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.change(screen.getByPlaceholderText("default"), {
      target: { value: "new-profile" },
    });
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.unsavedChanges",
      );
    });
    expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
  });

  it("shows info when no remote snapshot is found for download", async () => {
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValueOnce({
      empty: true,
    });
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );

    await waitFor(() => {
      expect(toastInfoMock).toHaveBeenCalledWith(
        "settings.webdavSync.noRemoteData",
      );
    });
    expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
  });

  it("blocks download when remote snapshot is incompatible", async () => {
    settingsApiMock.webdavSyncFetchRemoteInfo.mockResolvedValueOnce({
      deviceName: "Legacy Machine",
      createdAt: "2025-01-01T00:00:00Z",
      snapshotId: "legacy-snapshot",
      version: 1,
      compatible: false,
      artifacts: ["db.sql"],
    });
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.incompatibleVersion",
      );
    });
    expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    ).not.toBeInTheDocument();
  });

  it("shows error when download fails after confirmation", async () => {
    settingsApiMock.webdavSyncDownload.mockRejectedValueOnce(new Error("boom"));
    renderSection(baseConfig);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.webdavSync.download" }),
    );
    await waitFor(() => {
      expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalledTimes(
        1,
      );
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.webdavSync.confirmDownload.confirm",
      }),
    );

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.webdavSync.downloadFailed",
      );
    });
  });

  describe("sync conflicts (CCS-302)", () => {
    async function uploadAndHitConflict() {
      settingsApiMock.webdavSyncUpload.mockRejectedValueOnce(
        "[SYNC_CONFLICT] The remote data was updated on another device (laptop).",
      );
      renderSection(baseConfig);
      fireEvent.click(
        screen.getByRole("button", { name: "settings.webdavSync.upload" }),
      );
      await waitFor(() => {
        expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalled();
      });
      fireEvent.click(
        screen.getByRole("button", {
          name: "settings.webdavSync.confirmUpload.confirm",
        }),
      );
      await screen.findByText("settings.syncConflict.title");
    }

    it("shows the conflict dialog instead of an error toast", async () => {
      await uploadAndHitConflict();
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledWith(false);
      expect(toastErrorMock).not.toHaveBeenCalled();
      // marker is stripped from the detail
      expect(
        screen.getByText(
          "The remote data was updated on another device (laptop).",
        ),
      ).toBeInTheDocument();
    });

    it("overwrites the remote with force: true", async () => {
      await uploadAndHitConflict();
      fireEvent.click(
        screen.getByRole("button", {
          name: "settings.syncConflict.overwriteRemote",
        }),
      );
      await waitFor(() => {
        expect(settingsApiMock.webdavSyncUpload).toHaveBeenLastCalledWith(true);
      });
      await waitFor(() =>
        expect(toastSuccessMock).toHaveBeenCalledWith(
          "settings.webdavSync.uploadSuccess",
        ),
      );
    });

    it("downloads the remote data", async () => {
      await uploadAndHitConflict();
      fireEvent.click(
        screen.getByRole("button", {
          name: "settings.syncConflict.downloadRemote",
        }),
      );
      await waitFor(() => {
        expect(settingsApiMock.webdavSyncDownload).toHaveBeenCalledTimes(1);
      });
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledTimes(1);
    });

    it("cancel closes the dialog without syncing", async () => {
      await uploadAndHitConflict();
      fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
      await waitFor(() => {
        expect(
          screen.queryByText("settings.syncConflict.title"),
        ).not.toBeInTheDocument();
      });
      expect(settingsApiMock.webdavSyncDownload).not.toHaveBeenCalled();
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledTimes(1);
    });

    it("keeps the normal error toast for other upload failures", async () => {
      settingsApiMock.webdavSyncUpload.mockRejectedValueOnce(
        new Error("network down"),
      );
      renderSection(baseConfig);
      fireEvent.click(
        screen.getByRole("button", { name: "settings.webdavSync.upload" }),
      );
      await waitFor(() => {
        expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalled();
      });
      fireEvent.click(
        screen.getByRole("button", {
          name: "settings.webdavSync.confirmUpload.confirm",
        }),
      );
      await waitFor(() => {
        expect(toastErrorMock).toHaveBeenCalledWith(
          "settings.webdavSync.uploadFailed",
        );
      });
      expect(
        screen.queryByText("settings.syncConflict.title"),
      ).not.toBeInTheDocument();
    });

    it("shows the auto-sync paused banner when status source is conflict", () => {
      renderSection({
        ...baseConfig,
        autoSync: true,
        status: {
          lastError: "[SYNC_CONFLICT] Remote changed on desktop",
          lastErrorSource: "conflict",
        },
      });
      expect(
        screen.getByText("settings.syncConflict.autoSyncPausedTitle"),
      ).toBeInTheDocument();
      expect(screen.getByText("Remote changed on desktop")).toBeInTheDocument();
      expect(
        screen.queryByText("settings.webdavSync.autoSyncLastErrorTitle"),
      ).not.toBeInTheDocument();
    });

    it("shows the auto-sync paused banner for S3 too", () => {
      render(
        <QueryClientProvider client={new QueryClient()}>
          <WebdavSyncSection
            s3Config={{
              enabled: true,
              autoSync: true,
              bucket: "b",
              status: {
                lastError: "[SYNC_CONFLICT] Remote changed",
                lastErrorSource: "conflict",
              },
            }}
          />
        </QueryClientProvider>,
      );
      expect(
        screen.getByText("settings.syncConflict.autoSyncPausedTitle"),
      ).toBeInTheDocument();
    });
  });

  describe("secret storage backend (CCS-304)", () => {
    it("notes when the system keychain is used", async () => {
      renderSection(baseConfig);
      expect(
        await screen.findByText("settings.secretStorage.keychain"),
      ).toBeInTheDocument();
    });

    it("explains the file fallback", async () => {
      settingsApiMock.getSecretStorageBackend.mockResolvedValue("file");
      renderSection(baseConfig);
      expect(
        await screen.findByText("settings.secretStorage.file"),
      ).toBeInTheDocument();
      expect(
        screen.getByText("settings.secretStorage.fileHint"),
      ).toBeInTheDocument();
    });
  });

  describe("re-initialise remote (CCS-403/CCS-404)", () => {
    async function uploadAndHitMismatch() {
      settingsApiMock.webdavSyncUpload.mockRejectedValueOnce(
        "[sync.passphrase_mismatch] passphrase does not unlock the remote",
      );
      renderSection(baseConfig);
      fireEvent.click(
        screen.getByRole("button", { name: "settings.webdavSync.upload" }),
      );
      await waitFor(() => {
        expect(settingsApiMock.webdavSyncFetchRemoteInfo).toHaveBeenCalled();
      });
      fireEvent.click(
        screen.getByRole("button", {
          name: "settings.webdavSync.confirmUpload.confirm",
        }),
      );
      await screen.findByText("settings.syncReinit.title");
    }

    it("asks before re-keying and names the consequences", async () => {
      await uploadAndHitMismatch();
      expect(toastErrorMock).not.toHaveBeenCalled();
      expect(
        screen.getByText("settings.syncReinit.causeMismatch"),
      ).toBeInTheDocument();
      expect(
        screen.getByText("settings.syncReinit.consequenceDevices"),
      ).toBeInTheDocument();
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledTimes(1);
    });

    it("re-initialises only after explicit confirmation", async () => {
      await uploadAndHitMismatch();
      fireEvent.click(
        screen.getByRole("button", { name: "settings.syncReinit.confirm" }),
      );
      await waitFor(() => {
        expect(settingsApiMock.webdavSyncUpload).toHaveBeenLastCalledWith(
          true,
          true,
        );
      });
    });

    it("cancel leaves the remote alone", async () => {
      await uploadAndHitMismatch();
      fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
      await waitFor(() => {
        expect(
          screen.queryByText("settings.syncReinit.title"),
        ).not.toBeInTheDocument();
      });
      expect(settingsApiMock.webdavSyncUpload).toHaveBeenCalledTimes(1);
    });
  });
});
