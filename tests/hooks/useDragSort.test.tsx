import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi, beforeEach, afterAll } from "vitest";
import type { Provider } from "@/types";
import { useDragSort } from "@/hooks/useDragSort";

const updateSortOrderMock = vi.fn();
const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("@/lib/api", () => ({
  providersApi: {
    updateSortOrder: (...args: unknown[]) => updateSortOrderMock(...args),
    updateTrayMenu: () => Promise.resolve(true),
  },
}));

interface WrapperProps {
  children: ReactNode;
}

function createWrapper() {
  const queryClient = new QueryClient();

  const wrapper = ({ children }: WrapperProps) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );

  return { wrapper, queryClient };
}

const mockProviders: Record<string, Provider> = {
  a: {
    id: "a",
    name: "AAA",
    settingsConfig: {},
    sortIndex: 1,
    createdAt: 5,
  },
  b: {
    id: "b",
    name: "BBB",
    settingsConfig: {},
    sortIndex: 0,
    createdAt: 10,
  },
  c: {
    id: "c",
    name: "CCC",
    settingsConfig: {},
    createdAt: 1,
  },
};

describe("useDragSort", () => {
  beforeEach(() => {
    updateSortOrderMock.mockReset();
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    consoleErrorSpy.mockClear();
  });

  afterAll(() => {
    consoleErrorSpy.mockRestore();
  });

  it("should sort providers by sortIndex, createdAt, and name", () => {
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useDragSort(mockProviders, "claude"), {
      wrapper,
    });

    expect(result.current.sortedProviders.map((item) => item.id)).toEqual([
      "b",
      "a",
      "c",
    ]);
  });

  it("should call API and invalidate query cache after successful drag", async () => {
    updateSortOrderMock.mockResolvedValue(true);
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

    const { result } = renderHook(() => useDragSort(mockProviders, "claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.handleDragEnd({
        active: { id: "b" },
        over: { id: "a" },
      } as any);
    });

    expect(updateSortOrderMock).toHaveBeenCalledTimes(1);
    expect(updateSortOrderMock).toHaveBeenCalledWith(
      [
        { id: "a", sortIndex: 0 },
        { id: "b", sortIndex: 1 },
        { id: "c", sortIndex: 2 },
      ],
      "claude",
    );
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["providers", "claude"],
    });
    // UX-10: no success toast on every drag
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("shows the new order immediately, before the save resolves (UX-10)", async () => {
    let resolveSave!: () => void;
    updateSortOrderMock.mockReturnValue(
      new Promise<void>((r) => (resolveSave = r)),
    );
    const { wrapper, queryClient } = createWrapper();
    queryClient.setQueryData(["providers", "claude"], {
      providers: mockProviders,
      currentProviderId: "a",
    });

    const { result } = renderHook(() => useDragSort(mockProviders, "claude"), {
      wrapper,
    });
    expect(result.current.sortedProviders.map((p) => p.id)).toEqual([
      "b",
      "a",
      "c",
    ]);

    let drag!: Promise<void>;
    act(() => {
      drag = result.current.handleDragEnd({
        active: { id: "b" },
        over: { id: "a" },
      } as any);
    });
    await waitFor(() =>
      expect(result.current.sortedProviders.map((p) => p.id)).toEqual([
        "a",
        "b",
        "c",
      ]),
    );
    expect(updateSortOrderMock).toHaveBeenCalledTimes(1);
    // the cache already holds the new order (other views see it too)
    const cached = queryClient.getQueryData<{
      providers: Record<string, Provider>;
    }>(["providers", "claude"]);
    expect(cached?.providers.a.sortIndex).toBe(0);
    expect(cached?.providers.b.sortIndex).toBe(1);

    await act(async () => {
      resolveSave();
      await drag;
    });
    expect(result.current.sortedProviders.map((p) => p.id)).toEqual([
      "a",
      "b",
      "c",
    ]);
  });

  it("rolls the order back with an error toast when the save fails (UX-10)", async () => {
    updateSortOrderMock.mockRejectedValue(new Error("disk full"));
    const { wrapper, queryClient } = createWrapper();
    const original = { providers: mockProviders, currentProviderId: "a" };
    queryClient.setQueryData(["providers", "claude"], original);

    const { result } = renderHook(() => useDragSort(mockProviders, "claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.handleDragEnd({
        active: { id: "b" },
        over: { id: "a" },
      } as any);
    });

    expect(result.current.sortedProviders.map((p) => p.id)).toEqual([
      "b",
      "a",
      "c",
    ]);
    expect(queryClient.getQueryData(["providers", "claude"])).toEqual(original);
    expect(toastErrorMock).toHaveBeenCalledWith("provider.sortUpdateFailed");
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("should show error toast when drag operation fails", async () => {
    updateSortOrderMock.mockRejectedValue(new Error("network"));
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useDragSort(mockProviders, "claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.handleDragEnd({
        active: { id: "b" },
        over: { id: "a" },
      } as any);
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(consoleErrorSpy).toHaveBeenCalled();
  });

  it("should not trigger API call when there is no valid target", async () => {
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useDragSort(mockProviders, "claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.handleDragEnd({
        active: { id: "b" },
        over: null,
      } as any);
    });

    expect(updateSortOrderMock).not.toHaveBeenCalled();
  });
});
