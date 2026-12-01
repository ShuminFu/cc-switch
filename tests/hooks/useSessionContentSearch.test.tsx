// UX-07: session search covers message content via the backend.
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import type { SessionMeta } from "@/types";
import type { SessionSearchHit } from "@/lib/api/sessions";

const searchContents = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/sessions", () => ({
  sessionsApi: { searchContents },
}));

import {
  useSessionContentSearch,
  useSessionSearch,
} from "@/hooks/useSessionSearch";

const session = (id: string, title: string): SessionMeta => ({
  providerId: "claude",
  sessionId: id,
  title,
  sourcePath: `/s/${id}.jsonl`,
  lastActiveAt: Number(id.charCodeAt(0)),
});

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider
    client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
  >
    {children}
  </QueryClientProvider>
);

describe("session content search", () => {
  it("asks the backend (debounced, ≥ 2 chars) and indexes hits", async () => {
    searchContents.mockResolvedValue([
      {
        providerId: "claude",
        sessionId: "b",
        sourcePath: "/s/b.jsonl",
        snippet: "…refactor the proxy…",
      },
    ] satisfies SessionSearchHit[]);
    const { result, rerender } = renderHook(
      ({ q }) => useSessionContentSearch(q),
      { wrapper, initialProps: { q: "p" } },
    );
    expect(result.current.hits.size).toBe(0);
    rerender({ q: "proxy" });
    await waitFor(() => expect(result.current.hits.size).toBe(1));
    expect(searchContents).toHaveBeenCalledTimes(1);
    expect(searchContents).toHaveBeenCalledWith("proxy");
  });

  it("merges content matches after metadata matches, with a snippet", () => {
    const sessions = [session("a", "proxy work"), session("b", "misc")];
    const hits = new Map<string, SessionSearchHit>([
      [
        "claude\u0000/s/b.jsonl",
        {
          providerId: "claude",
          sessionId: "b",
          sourcePath: "/s/b.jsonl",
          snippet: "…refactor the proxy…",
        },
      ],
    ]);
    const { result } = renderHook(() =>
      useSessionSearch({
        sessions,
        providerFilter: "all",
        contentHits: hits,
      }),
    );
    const found = result.current.search("proxy").map((s) => s.sessionId);
    expect(found).toEqual(["a", "b"]);
    expect(result.current.snippetFor(sessions[1])).toBe("…refactor the proxy…");
    expect(result.current.snippetFor(sessions[0])).toBeUndefined();
  });
});
