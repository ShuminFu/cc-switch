import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";

import { UniversalProviderPanel } from "@/components/universal/UniversalProviderPanel";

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

vi.mock("@/components/universal/UniversalProviderFormModal", () => ({
  UniversalProviderFormModal: () => null,
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({ isOpen, confirmText, onConfirm }: any) =>
    isOpen ? (
      <button type="button" onClick={() => onConfirm(false)}>
        confirm:{confirmText}
      </button>
    ) : null,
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

const PROVIDER = {
  id: "uni",
  name: "Universal",
  providerType: "newapi",
  apps: { claude: true, codex: false, gemini: false },
  baseUrl: "https://universal.example",
  apiKey: "key",
  models: {},
};

describe("UniversalProviderPanel error toasts", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    Object.values(universalProvidersApiMock).forEach((mock) =>
      mock.mockReset(),
    );
    universalProvidersApiMock.getAll.mockResolvedValue({ uni: PROVIDER });
  });

  it("shows the backend reason when deleting is refused", async () => {
    const reason =
      "无法删除当前正在使用的供应商 (Cannot delete the provider that is currently in use)";
    universalProvidersApiMock.delete.mockRejectedValue(reason);

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle("common.delete"));
    fireEvent.click(await screen.findByText("confirm:common.delete"));

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    const [title, options] = toastErrorMock.mock.calls[0];
    expect(title).toBe("universalProvider.deleteError");
    expect(options).toEqual({ description: reason });
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("shows the backend reason when the live refresh of a sync fails", async () => {
    const reason = "统一供应商已同步，但刷新 live 配置失败: claude: boom";
    universalProvidersApiMock.sync.mockRejectedValue(new Error(reason));

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle("universalProvider.sync"));
    fireEvent.click(
      await screen.findByText("confirm:universalProvider.syncConfirm"),
    );

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    const [title, options] = toastErrorMock.mock.calls[0];
    expect(title).toBe("universalProvider.syncError");
    expect(options).toEqual({ description: reason });
  });
});
