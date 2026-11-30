import {
  renderHook,
  act,
  waitFor,
  render,
  screen,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useSessionFilters } from "@/hooks/useSessionFilters";
import { sessionsApi } from "@/lib/api/sessions";
import { SessionSearchSnippet } from "@/components/sessions/SessionSearchSnippet";
import type { SessionMeta } from "@/types";

const sessions: SessionMeta[] = [
  {
    providerId: "claude",
    sessionId: "c1",
    title: "Refactor parser",
    sourcePath: "/tmp/c1.jsonl",
  },
  {
    providerId: "codex",
    sessionId: "x1",
    title: "Write docs",
    sourcePath: "/tmp/x1.jsonl",
  },
];

const status = { enabled: true, indexedSessions: 2, indexing: false };

describe("UX-11: session content search", () => {
  afterEach(() => vi.restoreAllMocks());

  it("adds sessions found by message content after metadata matches", async () => {
    const search = vi.spyOn(sessionsApi, "search").mockResolvedValue({
      hits: [
        {
          providerId: "claude",
          sessionId: "c1",
          sourcePath: "/tmp/c1.jsonl",
          snippet: "the \u0001docs\u0002 mention it",
          role: "user",
          messageIndex: 3,
          matchCount: 2,
        },
      ],
      status,
    });
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "all", isLoading: false }),
    );
    act(() => result.current.setSearch("docs"));
    // Metadata match first (x1), content-only match appended (c1).
    await waitFor(() =>
      expect(result.current.filteredSessions.map((s) => s.sessionId)).toEqual([
        "x1",
        "c1",
      ]),
    );
    expect(search).toHaveBeenCalledWith("docs", 200);
    expect(
      result.current.contentHits.get("claude:c1:/tmp/c1.jsonl")?.matchCount,
    ).toBe(2);
  });

  it("respects the provider filter for content hits", async () => {
    vi.spyOn(sessionsApi, "search").mockResolvedValue({
      hits: [
        {
          providerId: "codex",
          sessionId: "x1",
          sourcePath: "/tmp/x1.jsonl",
          snippet: "\u0001parser\u0002",
          role: "assistant",
          messageIndex: 0,
          matchCount: 1,
        },
      ],
      status,
    });
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "claude", isLoading: false }),
    );
    act(() => result.current.setSearch("parser"));
    await waitFor(() => expect(result.current.contentHits.size).toBe(1));
    expect(result.current.filteredSessions.map((s) => s.sessionId)).toEqual([
      "c1",
    ]);
  });

  it("ignores backend errors", async () => {
    vi.spyOn(sessionsApi, "search").mockRejectedValue(new Error("offline"));
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "all", isLoading: false }),
    );
    act(() => result.current.setSearch("docs"));
    await waitFor(() =>
      expect(sessionsApi.search).toHaveBeenCalledWith("docs", 200),
    );
    expect(result.current.filteredSessions.map((s) => s.sessionId)).toEqual([
      "x1",
    ]);
  });

  it("highlights the marked match in a snippet", () => {
    render(<SessionSearchSnippet snippet={"…fix \u0001flaky\u0002 test"} />);
    expect(screen.getByText("flaky").tagName).toBe("MARK");
  });
});
