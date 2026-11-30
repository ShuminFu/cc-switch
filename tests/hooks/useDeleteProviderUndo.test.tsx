import { describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

const toastSuccess = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: vi.fn(),
    warning: vi.fn(),
  },
}));

const deleteMock = vi.fn().mockResolvedValue(true);
const addMock = vi.fn().mockResolvedValue(true);
vi.mock("@/lib/api", async (orig) => {
  const actual = await orig<typeof import("@/lib/api")>();
  return {
    ...actual,
    providersApi: {
      ...actual.providersApi,
      delete: (...a: unknown[]) => deleteMock(...a),
      add: (...a: unknown[]) => addMock(...a),
      updateTrayMenu: vi.fn().mockResolvedValue(true),
    },
  };
});

import { useDeleteProviderMutation } from "@/lib/query/mutations";

describe("provider delete undo (UX-12)", () => {
  it("undo re-adds the exact provider that was deleted", async () => {
    const qc = new QueryClient();
    const provider = {
      id: "p2",
      name: "Second",
      settingsConfig: { env: { KEY: "v" } },
      sortIndex: 3,
    };
    qc.setQueryData(["providers", "claude"], {
      providers: { p2: provider },
      currentProviderId: "p1",
    });
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(() => useDeleteProviderMutation("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync("p2");
    });
    expect(deleteMock).toHaveBeenCalledWith("p2", "claude");

    const options = toastSuccess.mock.calls.at(-1)?.[1];
    expect(options?.action?.label).toBeTruthy();
    await act(async () => {
      options.action.onClick();
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(addMock).toHaveBeenCalledWith(provider, "claude", false);
  });
});
