import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { UniversalProvider } from "@/types";

const apiMocks = vi.hoisted(() => ({
  getAll: vi.fn(),
  upsert: vi.fn(),
  sync: vi.fn(),
  delete: vi.fn(),
}));

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  universalProvidersApi: apiMocks,
}));

vi.mock("sonner", () => ({
  toast: toastMocks,
}));

// Stable `t` so callbacks that depend on it do not change on every render.
// The interpolated `error` is appended so tests can check what the toast says.
const translate = vi.hoisted(
  () => (key: string, options?: { error?: string }) =>
    options?.error === undefined ? key : `${key}: ${options.error}`,
);

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: translate }),
}));

vi.mock("@/components/universal/UniversalProviderCard", () => ({
  UniversalProviderCard: ({
    provider,
    onEdit,
    onDuplicate,
  }: {
    provider: UniversalProvider;
    onEdit: (provider: UniversalProvider) => void;
    onDuplicate: (provider: UniversalProvider) => void;
  }) => (
    <div>
      <span>{provider.name}</span>
      <button onClick={() => onEdit(provider)}>edit-{provider.id}</button>
      <button onClick={() => onDuplicate(provider)}>
        duplicate-{provider.id}
      </button>
    </div>
  ),
}));

vi.mock("@/components/universal/UniversalProviderFormModal", () => ({
  UniversalProviderFormModal: ({
    isOpen,
    editingProvider,
    onSave,
    onSaveAndSync,
  }: {
    isOpen: boolean;
    editingProvider?: UniversalProvider | null;
    onSave: (provider: UniversalProvider) => void;
    onSaveAndSync?: (provider: UniversalProvider) => void;
  }) =>
    isOpen && editingProvider ? (
      <div>
        <button onClick={() => onSave(editingProvider)}>form-save</button>
        <button onClick={() => onSaveAndSync?.(editingProvider)}>
          form-save-and-sync
        </button>
      </div>
    ) : null,
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: () => null,
}));

import { UniversalProviderPanel } from "@/components/universal/UniversalProviderPanel";

const provider: UniversalProvider = {
  id: "u1",
  name: "Relay",
  providerType: "newapi",
  apps: { claude: true, codex: true, gemini: true },
  baseUrl: "https://api.example.com",
  apiKey: "sk-test",
  models: {},
};

describe("UniversalProviderPanel", () => {
  beforeEach(() => {
    apiMocks.getAll.mockReset();
    apiMocks.upsert.mockReset();
    apiMocks.sync.mockReset();
    apiMocks.getAll.mockResolvedValue({ [provider.id]: provider });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("reloads the list and warns when save succeeds but sync fails", async () => {
    apiMocks.upsert.mockResolvedValue(true);
    apiMocks.sync.mockRejectedValue(new Error("sync boom"));
    vi.spyOn(console, "error").mockImplementation(() => {});

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByText("edit-u1"));
    fireEvent.click(screen.getByText("form-save-and-sync"));

    await waitFor(() => expect(toastMocks.warning).toHaveBeenCalledTimes(1));
    expect(toastMocks.warning).toHaveBeenCalledWith(
      "universalProvider.savedButSyncFailed: sync boom",
    );
    expect(toastMocks.error).not.toHaveBeenCalled();
    expect(apiMocks.upsert).toHaveBeenCalledWith(provider);
    expect(apiMocks.sync).toHaveBeenCalledWith("u1");
    await waitFor(() => expect(apiMocks.getAll).toHaveBeenCalledTimes(2));
  });

  it("reloads the list and warns when a duplicate is saved but sync fails", async () => {
    apiMocks.upsert.mockImplementation(async (saved: UniversalProvider) => {
      apiMocks.getAll.mockResolvedValue({
        [provider.id]: provider,
        [saved.id]: saved,
      });
      return true;
    });
    apiMocks.sync.mockRejectedValue("sync boom");
    vi.spyOn(console, "error").mockImplementation(() => {});

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByText("duplicate-u1"));

    await waitFor(() => expect(toastMocks.warning).toHaveBeenCalledTimes(1));
    expect(toastMocks.warning).toHaveBeenCalledWith(
      "universalProvider.savedButSyncFailed: sync boom",
    );
    expect(toastMocks.error).not.toHaveBeenCalled();
    expect(await screen.findByText("Relay copy")).toBeInTheDocument();
    expect(apiMocks.getAll).toHaveBeenCalledTimes(2);
  });

  it("falls back to a generic reason when the sync error has no message", async () => {
    apiMocks.upsert.mockResolvedValue(true);
    apiMocks.sync.mockRejectedValue({});
    vi.spyOn(console, "error").mockImplementation(() => {});

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByText("edit-u1"));
    fireEvent.click(screen.getByText("form-save-and-sync"));

    await waitFor(() =>
      expect(toastMocks.warning).toHaveBeenCalledWith(
        "universalProvider.savedButSyncFailed: common.unknown",
      ),
    );
  });

  it("reports a save error without syncing when upsert fails", async () => {
    apiMocks.upsert.mockRejectedValue(new Error("db boom"));
    vi.spyOn(console, "error").mockImplementation(() => {});

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByText("edit-u1"));
    fireEvent.click(screen.getByText("form-save-and-sync"));

    await waitFor(() =>
      expect(toastMocks.error).toHaveBeenCalledWith(
        "universalProvider.saveAndSyncError",
        { description: "db boom" },
      ),
    );
    expect(apiMocks.sync).not.toHaveBeenCalled();
    expect(toastMocks.warning).not.toHaveBeenCalled();
    expect(apiMocks.getAll).toHaveBeenCalledTimes(1);
  });

  it("shows the success toast and reloads when editing without sync", async () => {
    apiMocks.upsert.mockResolvedValue(true);

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByText("edit-u1"));
    fireEvent.click(screen.getByText("form-save"));

    await waitFor(() =>
      expect(toastMocks.success).toHaveBeenCalledWith(
        "universalProvider.updated",
      ),
    );
    expect(apiMocks.sync).not.toHaveBeenCalled();
    await waitFor(() => expect(apiMocks.getAll).toHaveBeenCalledTimes(2));
  });
});
