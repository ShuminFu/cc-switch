import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";

import { UniversalProviderPanel } from "@/components/universal/UniversalProviderPanel";
import type { UniversalProvider, UniversalProvidersMap } from "@/types";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

// A stable `t`: the panel reloads whenever `t` changes identity.
const translate = (key: string) => key;
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: translate }),
}));

// Every provider the form was opened with, so a test can check what a retry
// would start from.
const editingSeen: UniversalProvider[] = [];

// Like the real modal: the save callbacks are not awaited and the modal
// closes right away.
vi.mock("@/components/universal/UniversalProviderFormModal", () => ({
  UniversalProviderFormModal: ({
    isOpen,
    editingProvider,
    onSave,
    onSaveAndSync,
    onClose,
  }: any) => {
    if (!isOpen || !editingProvider) return null;
    editingSeen.push(editingProvider);
    const rotated = {
      ...editingProvider,
      name: "Rotated",
      baseUrl: "https://new.example",
      apiKey: "new-key",
    };
    return (
      <>
        <button
          type="button"
          onClick={() => {
            onSaveAndSync(rotated);
            onClose();
          }}
        >
          modal:save-and-sync
        </button>
        <button
          type="button"
          onClick={() => {
            onSave(rotated);
            onClose();
          }}
        >
          modal:save
        </button>
      </>
    );
  },
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: () => null,
}));

const { universalProvidersApiMock } = vi.hoisted(() => ({
  universalProvidersApiMock: {
    getAll: vi.fn(),
    get: vi.fn(),
    upsert: vi.fn(),
    delete: vi.fn(),
    sync: vi.fn(),
  },
}));

vi.mock("@/lib/api", () => ({
  universalProvidersApi: universalProvidersApiMock,
}));

const PROVIDER: UniversalProvider = {
  id: "uni",
  name: "Universal",
  providerType: "newapi",
  apps: { claude: true, codex: false, gemini: false },
  baseUrl: "https://old.example",
  apiKey: "old-key",
  models: {},
};

const LIVE_REFRESH_ERROR =
  "统一供应商已同步，但刷新 live 配置失败: gemini: bad json";

let stored: UniversalProvidersMap = {};

describe("UniversalProviderPanel reload after a partly failed save", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    editingSeen.length = 0;
    Object.values(universalProvidersApiMock).forEach((mock) =>
      mock.mockReset(),
    );
    stored = { uni: PROVIDER };
    universalProvidersApiMock.getAll.mockImplementation(async () => ({
      ...stored,
    }));
    universalProvidersApiMock.upsert.mockImplementation(
      async (provider: UniversalProvider) => {
        stored = { ...stored, [provider.id]: provider };
        return true;
      },
    );
    universalProvidersApiMock.sync.mockRejectedValue(
      new Error(LIVE_REFRESH_ERROR),
    );
  });

  it("shows what the backend stored when the sync fails after the save", async () => {
    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle("common.edit"));
    fireEvent.click(await screen.findByText("modal:save-and-sync"));

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    const [title, options] = toastErrorMock.mock.calls[0];
    expect(title).toBe("universalProvider.saveAndSyncError");
    expect(options).toEqual({ description: LIVE_REFRESH_ERROR });
    expect(stored.uni.apiKey).toBe("new-key");

    await waitFor(() =>
      expect(screen.getByText("Rotated")).toBeInTheDocument(),
    );
    expect(screen.getByText("https://new.example")).toBeInTheDocument();
    expect(universalProvidersApiMock.getAll).toHaveBeenCalledTimes(2);

    // A retry starts from the stored provider, not the stale card.
    fireEvent.click(screen.getByTitle("common.edit"));
    await screen.findByText("modal:save-and-sync");
    expect(editingSeen.at(-1)?.apiKey).toBe("new-key");
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
  });

  it("does not reload when the save itself fails", async () => {
    universalProvidersApiMock.upsert.mockRejectedValue(new Error("db locked"));

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle("common.edit"));
    fireEvent.click(await screen.findByText("modal:save-and-sync"));

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(universalProvidersApiMock.sync).not.toHaveBeenCalled();
    expect(universalProvidersApiMock.getAll).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Universal")).toBeInTheDocument();
  });

  it("shows the stored copy when the sync of a duplicate fails", async () => {
    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle("universalProvider.duplicate"));

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(toastErrorMock.mock.calls[0][0]).toBe(
      "universalProvider.duplicateError",
    );
    expect(Object.keys(stored)).toHaveLength(2);
    await waitFor(() =>
      expect(screen.getByText("Universal copy")).toBeInTheDocument(),
    );
    expect(universalProvidersApiMock.upsert).toHaveBeenCalledTimes(1);
    expect(universalProvidersApiMock.sync).toHaveBeenCalledTimes(1);
  });
});
