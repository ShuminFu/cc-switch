import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import { describe, expect, it, vi, beforeEach, afterAll } from "vitest";
import type { Provider } from "@/types";
import type { ProvidersQueryData } from "@/lib/query/queries";
import { useDragSort } from "@/hooks/useDragSort";

const updateSortOrderMock = vi.fn();
const updateTrayMenuMock = vi.fn();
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
    updateTrayMenu: (...args: unknown[]) => updateTrayMenuMock(...args),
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
    updateTrayMenuMock.mockReset();
    updateTrayMenuMock.mockResolvedValue(true);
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

  describe("optimistic reorder", () => {
    const providersKey = ["providers", "claude"];
    const dragBOverA = { active: { id: "b" }, over: { id: "a" } } as any;

    function deferred<T>() {
      let resolve!: (value: T) => void;
      let reject!: (reason: unknown) => void;
      const promise = new Promise<T>((res, rej) => {
        resolve = res;
        reject = rej;
      });
      return { promise, resolve, reject };
    }

    function seedCache(queryClient: QueryClient): ProvidersQueryData {
      const data: ProvidersQueryData = {
        providers: structuredClone(mockProviders),
        currentProviderId: "b",
      };
      queryClient.setQueryData(providersKey, data);
      return structuredClone(data);
    }

    const cachedSortIndexes = (queryClient: QueryClient) => {
      const data = queryClient.getQueryData<ProvidersQueryData>(providersKey);
      return Object.fromEntries(
        Object.entries(data?.providers ?? {}).map(([id, provider]) => [
          id,
          provider.sortIndex,
        ]),
      );
    };

    it("writes the new order to the cache before updateSortOrder resolves", async () => {
      const pending = deferred<boolean>();
      updateSortOrderMock.mockReturnValue(pending.promise);
      const { wrapper, queryClient } = createWrapper();
      const original = seedCache(queryClient);
      const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

      const { result } = renderHook(
        () => useDragSort(mockProviders, "claude"),
        { wrapper },
      );

      let dragDone!: Promise<void>;
      act(() => {
        dragDone = result.current.handleDragEnd(dragBOverA);
      });

      await waitFor(() => expect(updateSortOrderMock).toHaveBeenCalledTimes(1));
      expect(cachedSortIndexes(queryClient)).toEqual({ a: 0, b: 1, c: 2 });
      const optimistic =
        queryClient.getQueryData<ProvidersQueryData>(providersKey);
      expect(optimistic?.currentProviderId).toBe("b");
      expect(optimistic?.providers.c).toEqual({
        ...original.providers.c,
        sortIndex: 2,
      });
      expect(invalidateSpy).not.toHaveBeenCalled();

      await act(async () => {
        pending.resolve(true);
        await dragDone;
      });

      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: providersKey });
      expect(invalidateSpy).toHaveBeenCalledWith({
        queryKey: ["failoverQueue", "claude"],
      });
      expect(updateTrayMenuMock).toHaveBeenCalledTimes(1);
      expect(toastSuccessMock).toHaveBeenCalledTimes(1);
      expect(toastErrorMock).not.toHaveBeenCalled();
    });

    it("restores the pre-drag cache when updateSortOrder rejects", async () => {
      const pending = deferred<boolean>();
      updateSortOrderMock.mockReturnValue(pending.promise);
      const { wrapper, queryClient } = createWrapper();
      const original = seedCache(queryClient);
      const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

      const { result } = renderHook(
        () => useDragSort(mockProviders, "claude"),
        { wrapper },
      );

      let dragDone!: Promise<void>;
      act(() => {
        dragDone = result.current.handleDragEnd(dragBOverA);
      });

      await waitFor(() => expect(updateSortOrderMock).toHaveBeenCalledTimes(1));
      expect(cachedSortIndexes(queryClient)).toEqual({ a: 0, b: 1, c: 2 });

      await act(async () => {
        pending.reject(new Error("disk full"));
        await dragDone;
      });

      expect(queryClient.getQueryData(providersKey)).toEqual(original);
      expect(toastErrorMock).toHaveBeenCalledTimes(1);
      expect(toastSuccessMock).not.toHaveBeenCalled();
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: providersKey });
      expect(updateTrayMenuMock).not.toHaveBeenCalled();
    });
  });

  describe("name tie-break collation", () => {
    // ja-JP orders JIS level-1 kanji by reading (亜 before 一); en-US falls
    // back to code point order for Han (一 before 亜).
    const kanjiProviders: Record<string, Provider> = {
      ichi: { id: "ichi", name: "一", settingsConfig: {} },
      a: { id: "a", name: "亜", settingsConfig: {} },
    };

    const sortedIdsFor = async (language: string) => {
      const previous = i18n.language;
      await i18n.changeLanguage(language);
      try {
        const { wrapper } = createWrapper();
        const { result } = renderHook(
          () => useDragSort(kanjiProviders, "claude"),
          { wrapper },
        );
        return result.current.sortedProviders.map((item) => item.id);
      } finally {
        await i18n.changeLanguage(previous);
      }
    };

    it("uses ja-JP collation when the UI language is Japanese", async () => {
      expect(await sortedIdsFor("ja")).toEqual(["a", "ichi"]);
    });

    it("keeps en-US collation for English", async () => {
      expect(await sortedIdsFor("en")).toEqual(["ichi", "a"]);
    });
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
