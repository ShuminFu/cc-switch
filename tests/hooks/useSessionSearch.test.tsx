import { renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useSessionSearch } from "@/hooks/useSessionSearch";
import type { SessionMeta } from "@/types";

const sessions: SessionMeta[] = [
  {
    providerId: "claude",
    sessionId: "s-old",
    title: "Refactor database layer",
    projectDir: "/work/alpha",
    lastActiveAt: 100,
  },
  {
    providerId: "codex",
    sessionId: "s-new",
    title: "Fix proxy failover",
    summary: "circuit breaker tuning",
    projectDir: "/work/beta",
    lastActiveAt: 300,
  },
  {
    providerId: "claude",
    sessionId: "s-mid",
    title: "Write release notes",
    createdAt: 200,
  },
];

describe("useSessionSearch", () => {
  it("returns all sessions sorted by recency for an empty query", () => {
    const { result } = renderHook(() =>
      useSessionSearch({ sessions, providerFilter: "all" }),
    );
    expect(result.current.search("   ").map((s) => s.sessionId)).toEqual([
      "s-new",
      "s-mid",
      "s-old",
    ]);
  });

  it("matches titles, summaries and project directories", () => {
    const { result } = renderHook(() =>
      useSessionSearch({ sessions, providerFilter: "all" }),
    );
    expect(result.current.search("failover").map((s) => s.sessionId)).toEqual([
      "s-new",
    ]);
    expect(result.current.search("breaker").map((s) => s.sessionId)).toEqual([
      "s-new",
    ]);
    expect(result.current.search("alpha").map((s) => s.sessionId)).toEqual([
      "s-old",
    ]);
    expect(result.current.search("nomatch-xyz")).toEqual([]);
  });

  it("restricts results to the selected provider", () => {
    const { result } = renderHook(() =>
      useSessionSearch({ sessions, providerFilter: "claude" }),
    );
    expect(result.current.search("").map((s) => s.sessionId)).toEqual([
      "s-mid",
      "s-old",
    ]);
    expect(result.current.search("failover")).toEqual([]);
  });
});
