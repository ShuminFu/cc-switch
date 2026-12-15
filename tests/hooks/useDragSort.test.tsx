import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import { describe, expect, it, vi, beforeEach, afterAll } from "vitest";
import type { Provider } from "@/types";
import { useDragSort } from "@/hooks/useDragSort";
import { providerKeys } from "@/lib/query/keys";
import type { ProvidersQueryData } from "@/lib/query/queries";
import i18n from "i18next";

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

  it("collates provider names with the UI language's locale", async () => {
    const previous = i18n.language;
    await i18n.changeLanguage("ja");
    const compareSpy = vi.spyOn(String.prototype, "localeCompare");
    try {
      const { wrapper } = createWrapper();
      renderHook(
        () =>
          useDragSort(
            {
              x: { id: "x", name: "X", settingsConfig: {}, createdAt: 1 },
              y: { id: "y", name: "Y", settingsConfig: {}, createdAt: 1 },
            },
            "claude",
          ),
        { wrapper },
      );
      expect(compareSpy).toHaveBeenCalledWith(expect.any(String), "ja-JP");
    } finally {
      compareSpy.mockRestore();
      await i18n.changeLanguage(previous);
    }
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
    expect(toastSuccessMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).not.toHaveBeenCalled();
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

  it("shows the new order before the save resolves and restores it if the save fails (CCS-292)", async () => {
    const { wrapper, queryClient } = createWrapper();
    const listKey = providerKeys.list("claude");
    const saved: ProvidersQueryData = {
      providers: mockProviders,
      currentProviderId: "a",
    };
    queryClient.setQueryData(listKey, saved);
    let rejectSave!: (error: Error) => void;
    updateSortOrderMock.mockReturnValue(
      new Promise((_resolve, reject) => {
        rejectSave = reject;
      }),
    );

    // The list comes from the providers query, as in ProvidersView.
    const { result } = renderHook(
      () => {
        const { data } = useQuery({
          queryKey: listKey,
          queryFn: async () => saved,
          staleTime: Infinity,
        });
        return useDragSort(data?.providers ?? {}, "claude");
      },
      { wrapper },
    );
    const order = () => result.current.sortedProviders.map((item) => item.id);
    expect(order()).toEqual(["b", "a", "c"]);

    let drag!: Promise<void>;
    act(() => {
      drag = result.current.handleDragEnd({
        active: { id: "b" },
        over: { id: "a" },
      } as any);
    });

    await waitFor(() => expect(order()).toEqual(["a", "b", "c"]));
    expect(updateSortOrderMock).toHaveBeenCalledTimes(1);

    await act(async () => {
      rejectSave(new Error("disk full"));
      await drag;
    });

    await waitFor(() => expect(order()).toEqual(["b", "a", "c"]));
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
  });

  it("reloads the saved order after the save fails (CCS-292 follow-up)", async () => {
    const { wrapper, queryClient } = createWrapper();
    const listKey = providerKeys.list("claude");
    let saved: ProvidersQueryData = {
      providers: mockProviders,
      currentProviderId: "a",
    };
    queryClient.setQueryData(listKey, saved);
    updateSortOrderMock.mockRejectedValue(new Error("disk full"));

    const { result } = renderHook(
      () => {
        const { data } = useQuery({
          queryKey: listKey,
          queryFn: async () => saved,
          staleTime: Infinity,
        });
        return useDragSort(data?.providers ?? {}, "claude");
      },
      { wrapper },
    );
    const order = () => result.current.sortedProviders.map((item) => item.id);
    expect(order()).toEqual(["b", "a", "c"]);

    // Another change, saved while this drag was in flight, moved c first.
    saved = {
      ...saved,
      providers: { ...mockProviders, c: { ...mockProviders.c, sortIndex: -1 } },
    };
    await act(async () => {
      await result.current.handleDragEnd({
        active: { id: "b" },
        over: { id: "a" },
      } as any);
    });

    await waitFor(() => expect(order()).toEqual(["c", "b", "a"]));
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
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
