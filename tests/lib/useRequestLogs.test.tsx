import type { ReactNode } from "react";
import { renderHook, waitFor, act } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { useRequestLogs } from "@/lib/query/usage";
import type { LogFilters, PaginatedLogs } from "@/types/usage";
import { createTestQueryClient } from "../utils/testQueryClient";

const getRequestLogsMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api/usage", () => ({
  usageApi: {
    getRequestLogs: (...args: unknown[]) => getRequestLogsMock(...args),
  },
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

const pageOf = (page: number, ids: string[]): PaginatedLogs => ({
  data: ids.map((requestId) => ({
    requestId,
    providerId: "p1",
    appType: "claude",
    model: "claude-sonnet",
    costMultiplier: "1",
    inputTokens: 1,
    outputTokens: 1,
    cacheReadTokens: 0,
    cacheCreationTokens: 0,
    inputCostUsd: "0",
    outputCostUsd: "0",
    cacheReadCostUsd: "0",
    cacheCreationCostUsd: "0",
    totalCostUsd: "0",
    isStreaming: false,
    latencyMs: 1,
    statusCode: 200,
    createdAt: 1_710_000_000,
  })),
  total: 40,
  page,
  pageSize: 20,
});

function createWrapper() {
  const queryClient = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, queryClient };
}

describe("useRequestLogs", () => {
  beforeEach(() => {
    getRequestLogsMock.mockReset();
  });

  it("keeps previous page data while the next page loads", async () => {
    const page1 = pageOf(0, ["a", "b"]);
    const page2 = pageOf(1, ["c", "d"]);
    const page2Request = deferred<PaginatedLogs>();
    getRequestLogsMock.mockImplementation(
      (_filters: LogFilters, page: number) =>
        page === 0 ? Promise.resolve(page1) : page2Request.promise,
    );

    const { wrapper } = createWrapper();
    const { result, rerender } = renderHook(
      ({ page }: { page: number }) =>
        useRequestLogs({
          filters: { statusClass: "error" },
          range: { preset: "today" },
          page,
          pageSize: 20,
          options: { refetchInterval: false },
        }),
      { wrapper, initialProps: { page: 0 } },
    );

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data).toBe(page1);
    expect(result.current.isPlaceholderData).toBe(false);

    rerender({ page: 1 });

    await waitFor(() => expect(getRequestLogsMock).toHaveBeenCalledTimes(2));
    // While page 2 is pending, page 1 stays available as placeholder data.
    expect(result.current.data).toBe(page1);
    expect(result.current.isPlaceholderData).toBe(true);
    expect(result.current.isLoading).toBe(false);

    const [filters, page, pageSize] = getRequestLogsMock.mock.calls[1];
    expect(filters).toEqual(expect.objectContaining({ statusClass: "error" }));
    expect(filters.startDate).toEqual(expect.any(Number));
    expect(filters.endDate).toEqual(expect.any(Number));
    expect([page, pageSize]).toEqual([1, 20]);

    await act(async () => {
      page2Request.resolve(page2);
    });

    await waitFor(() => expect(result.current.data).toBe(page2));
    expect(result.current.isPlaceholderData).toBe(false);
  });

  it("puts statusClass into the cache key", async () => {
    getRequestLogsMock.mockImplementation(
      async (filters: LogFilters, page: number) =>
        pageOf(page, [filters.statusClass ?? "all"]),
    );

    const { wrapper } = createWrapper();
    const { result, rerender } = renderHook(
      ({ filters }: { filters: LogFilters }) =>
        useRequestLogs({
          filters,
          range: { preset: "today" },
          options: { refetchInterval: false },
        }),
      { wrapper, initialProps: { filters: {} as LogFilters } },
    );

    await waitFor(() =>
      expect(result.current.data?.data[0]?.requestId).toBe("all"),
    );

    rerender({ filters: { statusClass: "5xx" } });
    await waitFor(() =>
      expect(result.current.data?.data[0]?.requestId).toBe("5xx"),
    );
    expect(getRequestLogsMock).toHaveBeenCalledTimes(2);
  });
});
