import { describe, expect, it } from "vitest";
import { renderHook } from "@testing-library/react";
import { useSessionSearch } from "@/hooks/useSessionSearch";
import type { SessionMeta } from "@/types";

const sessions: SessionMeta[] = [
  {
    providerId: "claude",
    sessionId: "aaa-111",
    title: "Refactor proxy forwarder",
    lastActiveAt: 100,
  },
  {
    providerId: "codex",
    sessionId: "bbb-222",
    title: "Fix proxy timeout",
    lastActiveAt: 300,
  },
  {
    providerId: "claude",
    sessionId: "ccc-333",
    title: "Write changelog",
    projectDir: "/work/ccswitch",
    lastActiveAt: 200,
  },
];

describe("useSessionSearch (PERF-03)", () => {
  it("returns all sessions by recency when the query is empty", () => {
    const { result } = renderHook(() =>
      useSessionSearch({ sessions, providerFilter: "all" }),
    );
    expect(result.current.search("").map((s) => s.sessionId)).toEqual([
      "bbb-222",
      "ccc-333",
      "aaa-111",
    ]);
  });

  it("prefix search is sorted by recency and filtered by provider afterwards", () => {
    const { result, rerender } = renderHook(
      ({ filter }) => useSessionSearch({ sessions, providerFilter: filter }),
      { initialProps: { filter: "all" } },
    );
    expect(result.current.search("prox").map((s) => s.sessionId)).toEqual([
      "bbb-222",
      "aaa-111",
    ]);
    rerender({ filter: "claude" });
    expect(result.current.search("prox").map((s) => s.sessionId)).toEqual([
      "aaa-111",
    ]);
  });

  it("falls back to substring matching when the prefix index has no hit", () => {
    const { result } = renderHook(() =>
      useSessionSearch({ sessions, providerFilter: "all" }),
    );
    expect(result.current.search("switch").map((s) => s.sessionId)).toEqual([
      "ccc-333",
    ]);
  });
});
