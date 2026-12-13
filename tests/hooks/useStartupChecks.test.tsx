import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useStartupChecks } from "@/hooks/useStartupChecks";

const toastErrorMock = vi.fn();
const toastSuccessMock = vi.fn();
const invokeMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/lib/api/invoke", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@/lib/api/env", () => ({
  checkAllEnvConflicts: vi.fn().mockResolvedValue({}),
  checkEnvConflicts: vi.fn().mockResolvedValue([]),
}));

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient();
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

describe("useStartupChecks settings load failure", () => {
  beforeEach(() => {
    toastErrorMock.mockReset();
    toastSuccessMock.mockReset();
    invokeMock.mockReset();
  });

  it("shows a persistent notice whose action resets settings", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_settings_load_failure") {
        return {
          path: "/home/u/.cc-switch/settings.json",
          backupPath: "/home/u/.cc-switch/settings.json.corrupt-1",
          error: "expected value",
        };
      }
      return null;
    });

    renderHook(() => useStartupChecks("claude"), { wrapper });

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        "migration.settingsLoadFailedTitle",
        expect.objectContaining({
          description: "migration.settingsLoadFailedDescription",
          duration: Infinity,
        }),
      ),
    );

    const options = toastErrorMock.mock.calls.find(
      ([title]) => title === "migration.settingsLoadFailedTitle",
    )?.[1] as { action: { onClick: () => void } };
    options.action.onClick();

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "reset_settings_after_load_failure",
      ),
    );
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "migration.settingsResetSuccess",
      ),
    );
  });

  it("stays silent when settings loaded fine", async () => {
    invokeMock.mockResolvedValue(null);
    renderHook(() => useStartupChecks("claude"), { wrapper });
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("get_settings_load_failure"),
    );
    expect(toastErrorMock).not.toHaveBeenCalled();
  });
});
