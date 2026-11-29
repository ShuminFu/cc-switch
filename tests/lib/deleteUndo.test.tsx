import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, act } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

const toastSuccess = vi.fn();
const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

const getAll = vi.fn();
const del = vi.fn();
const add = vi.fn();
const updateTrayMenu = vi.fn();
const trashList = vi.fn();
const trashRestore = vi.fn();
vi.mock("@/lib/api", () => ({
  providersApi: {
    getAll: (...a: unknown[]) => getAll(...a),
    delete: (...a: unknown[]) => del(...a),
    add: (...a: unknown[]) => add(...a),
    updateTrayMenu: (...a: unknown[]) => updateTrayMenu(...a),
  },
  trashApi: {
    list: (...a: unknown[]) => trashList(...a),
    restore: (...a: unknown[]) => trashRestore(...a),
  },
  sessionsApi: {},
  settingsApi: {},
}));

import { useDeleteProviderMutation } from "@/lib/query/mutations";

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient();
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

describe("FEAT-16: undo provider deletion", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    updateTrayMenu.mockResolvedValue(true);
    trashList.mockResolvedValue([]);
  });

  it("restores through the backend trash when a snapshot exists", async () => {
    const provider = { id: "p2", name: "Two", settingsConfig: {} };
    getAll.mockResolvedValue({ p2: provider });
    del.mockResolvedValue(true);
    trashList.mockResolvedValue([
      { id: "t1", kind: "provider", app: "claude", itemId: "p2" },
    ]);
    trashRestore.mockResolvedValue(undefined);
    const { result } = renderHook(() => useDeleteProviderMutation("claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.mutateAsync("p2");
    });
    const options = toastSuccess.mock.calls[0][1] as {
      action: { onClick: () => Promise<void> };
    };
    await act(async () => {
      await options.action.onClick();
    });
    expect(trashRestore).toHaveBeenCalledWith("t1");
    expect(add).not.toHaveBeenCalled();
  });

  it("offers an undo action that re-adds the deleted provider", async () => {
    const provider = { id: "p1", name: "One", settingsConfig: {} };
    getAll.mockResolvedValue({ p1: provider });
    del.mockResolvedValue(true);
    add.mockResolvedValue(true);

    const { result } = renderHook(() => useDeleteProviderMutation("claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.mutateAsync("p1");
    });

    expect(del).toHaveBeenCalledWith("p1", "claude");
    const options = toastSuccess.mock.calls[0][1] as {
      action?: { onClick: () => Promise<void> };
    };
    expect(options.action).toBeDefined();
    await act(async () => {
      await options.action!.onClick();
    });
    expect(add).toHaveBeenCalledWith(provider, "claude", false);
  });

  it("omits undo when the snapshot could not be taken", async () => {
    getAll.mockRejectedValue(new Error("boom"));
    del.mockResolvedValue(true);
    const { result } = renderHook(() => useDeleteProviderMutation("claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.mutateAsync("p1");
    });
    const options = toastSuccess.mock.calls[0][1] as { action?: unknown };
    expect(options.action).toBeUndefined();
  });
});
