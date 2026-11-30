import { renderHook, act } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import {
  SESSION_GROUP_EXPANSION_STORAGE_KEY,
  SESSION_LIST_VIEW_MODE_STORAGE_KEY,
  useSessionFilters,
} from "@/hooks/useSessionFilters";
import type { SessionMeta } from "@/types";

const sessions: SessionMeta[] = [
  {
    providerId: "claude",
    sessionId: "c1",
    title: "Refactor parser",
    projectDir: "/work/alpha",
    sourcePath: "/tmp/c1.jsonl",
  },
  {
    providerId: "codex",
    sessionId: "x1",
    title: "Write docs",
    projectDir: "/work/beta",
    sourcePath: "/tmp/x1.jsonl",
  },
];

describe("useSessionFilters", () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it("starts filtered to the current app", () => {
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "claude", isLoading: false }),
    );
    expect(result.current.providerFilter).toBe("claude");
    expect(result.current.filteredSessions.map((s) => s.sessionId)).toEqual([
      "c1",
    ]);
  });

  it("shows every provider when the filter is 'all'", () => {
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "claude", isLoading: false }),
    );
    act(() => result.current.setProviderFilter("all"));
    expect(result.current.filteredSessions).toHaveLength(2);
    expect(
      result.current.groupedSessions.map((g) => g.providerId).sort(),
    ).toEqual(["claude", "codex"]);
  });

  it("persists the list view mode", () => {
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "claude", isLoading: false }),
    );
    expect(result.current.listViewMode).toBe("flat");
    act(() => result.current.setListViewMode("grouped"));
    expect(result.current.listViewMode).toBe("grouped");
    expect(
      window.localStorage.getItem(SESSION_LIST_VIEW_MODE_STORAGE_KEY),
    ).toBe("grouped");
  });

  it("reads the stored view mode on mount", () => {
    window.localStorage.setItem(SESSION_LIST_VIEW_MODE_STORAGE_KEY, "grouped");
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "claude", isLoading: false }),
    );
    expect(result.current.listViewMode).toBe("grouped");
  });

  it("toggles, persists and collapses group expansion", () => {
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "all", isLoading: false }),
    );
    act(() => result.current.toggleProviderGroup("claude"));
    expect(result.current.expandedProviderGroups.has("claude")).toBe(true);
    const stored = JSON.parse(
      window.localStorage.getItem(SESSION_GROUP_EXPANSION_STORAGE_KEY) ?? "{}",
    );
    expect(stored.expandedProviderIds).toEqual(["claude"]);

    act(() => result.current.toggleProviderGroup("claude"));
    expect(result.current.expandedProviderGroups.has("claude")).toBe(false);

    act(() => {
      result.current.toggleProviderGroup("codex");
      result.current.toggleDirectoryGroup("some-dir");
    });
    act(() => result.current.handleCollapseAllGroups());
    expect(result.current.expandedProviderGroups.size).toBe(0);
    expect(result.current.expandedDirectoryGroups.size).toBe(0);
  });

  it("drops stored expansion keys for providers that no longer exist", () => {
    window.localStorage.setItem(
      SESSION_GROUP_EXPANSION_STORAGE_KEY,
      JSON.stringify({
        expandedProviderIds: ["claude", "gone"],
        expandedDirectoryKeys: [],
      }),
    );
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "all", isLoading: false }),
    );
    expect([...result.current.expandedProviderGroups]).toEqual(["claude"]);
  });

  it("filters by search text", () => {
    const { result } = renderHook(() =>
      useSessionFilters({ sessions, appId: "all", isLoading: false }),
    );
    act(() => result.current.setSearch("docs"));
    expect(result.current.filteredSessions.map((s) => s.sessionId)).toEqual([
      "x1",
    ]);
  });
});
