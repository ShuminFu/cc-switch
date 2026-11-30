import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";

const getMessagesPage = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", async (orig) => {
  const actual = await orig<typeof import("@/lib/api")>();
  return {
    ...actual,
    sessionsApi: { ...actual.sessionsApi, getMessagesPage },
  };
});

import {
  SESSION_MESSAGES_PAGE_SIZE,
  useSessionMessagesQuery,
} from "@/lib/query/queries";

const total = SESSION_MESSAGES_PAGE_SIZE + 3;
getMessagesPage.mockImplementation(
  async (_p: string, _s: string, offset: number, limit: number) => {
    const end = Math.min(total, offset + limit);
    return {
      messages: Array.from({ length: end - offset }, (_, i) => ({
        role: "user",
        content: `m${offset + i}`,
      })),
      offset,
      hasMore: end < total,
    };
  },
);

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider
    client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
  >
    {children}
  </QueryClientProvider>
);

describe("useSessionMessagesQuery (SESS-04)", () => {
  it("loads the first page, then appends the next one with global indices", async () => {
    const { result } = renderHook(
      () => useSessionMessagesQuery("claude", "/s.jsonl"),
      { wrapper },
    );
    await waitFor(() =>
      expect(result.current.data?.length).toBe(SESSION_MESSAGES_PAGE_SIZE),
    );
    expect(result.current.hasNextPage).toBe(true);
    expect(getMessagesPage).toHaveBeenLastCalledWith(
      "claude",
      "/s.jsonl",
      0,
      SESSION_MESSAGES_PAGE_SIZE,
      false,
    );

    await act(async () => {
      await result.current.fetchNextPage();
    });
    await waitFor(() => expect(result.current.data?.length).toBe(total));
    expect(result.current.data?.[SESSION_MESSAGES_PAGE_SIZE].content).toBe(
      `m${SESSION_MESSAGES_PAGE_SIZE}`,
    );
    expect(result.current.hasNextPage).toBe(false);
  });

  it("stays idle without a selected session", () => {
    getMessagesPage.mockClear();
    renderHook(() => useSessionMessagesQuery(undefined, undefined), {
      wrapper,
    });
    expect(getMessagesPage).not.toHaveBeenCalled();
  });
});
