import { renderHook } from "@testing-library/react";
import FlexSearch from "flexsearch";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useSessionSearch } from "@/hooks/useSessionSearch";
import type { SessionMeta } from "@/types";

// Wrap the real library so index constructions can be counted while search
// results (scores and tie order) stay exactly those of FlexSearch.
vi.mock("flexsearch", async (importOriginal) => {
  const actual = await importOriginal<typeof import("flexsearch")>();
  const Index = vi.fn(function (
    options: ConstructorParameters<typeof actual.default.Index>[0],
  ) {
    return new actual.default.Index(options);
  });
  return { default: { ...actual.default, Index } };
});

const indexConstructor = vi.mocked(FlexSearch.Index);

const session = (
  providerId: string,
  sessionId: string,
  title: string,
  lastActiveAt: number,
  projectDir = `/work/${providerId}`,
): SessionMeta => ({
  providerId,
  sessionId,
  title,
  summary: `${title} summary`,
  projectDir,
  createdAt: 1,
  lastActiveAt,
  sourcePath: `/data/${providerId}/${sessionId}.jsonl`,
});

// Interleaved providers; several sessions match the same terms at different
// positions (different scores) and some tie, so index order matters.
const SESSIONS: SessionMeta[] = [
  session("claude", "c-1", "deploy pipeline fix", 50),
  session("codex", "x-1", "refactor the deploy script", 90),
  session("claude", "c-2", "notes about a deploy", 10),
  session("gemini", "g-1", "deploy", 70),
  session("codex", "x-2", "fix flaky test", 30, "/work/api"),
  session("claude", "c-3", "fix deploy rollback", 80, "/work/api"),
  session("codex", "x-3", "deploy deploy deploy", 20),
  session("gemini", "g-2", "unrelated chat", 60, "/work/api"),
  session("claude", "c-4", "deploy", 40),
];

/** The previous implementation: one index per provider-filtered list. */
const searchWithPerProviderIndex = async (
  sessions: SessionMeta[],
  providerFilter: string,
  query: string,
): Promise<SessionMeta[]> => {
  const { default: ActualFlexSearch } =
    await vi.importActual<typeof import("flexsearch")>("flexsearch");
  const scoped =
    providerFilter === "all"
      ? sessions
      : sessions.filter((s) => s.providerId === providerFilter);
  const index = new ActualFlexSearch.Index({ tokenize: "full", resolution: 9 });
  scoped.forEach((s, idx) => {
    index.add(
      idx,
      [s.sessionId, s.title, s.summary, s.projectDir, s.sourcePath]
        .filter(Boolean)
        .join(" "),
    );
  });
  const ids = index.search(query.trim(), { limit: scoped.length }) as number[];
  return ids.map((idx) => scoped[idx]);
};

const ids = (sessions: SessionMeta[]) => sessions.map((s) => s.sessionId);

const renderSearch = (sessions: SessionMeta[], providerFilter: string) =>
  renderHook(
    (props: { sessions: SessionMeta[]; providerFilter: string }) =>
      useSessionSearch(props),
    { initialProps: { sessions, providerFilter } },
  );

describe("useSessionSearch", () => {
  beforeEach(() => {
    indexConstructor.mockClear();
  });

  it("does not build an index until a query is entered", () => {
    const { result, rerender } = renderSearch(SESSIONS, "claude");

    expect(result.current.search("")).toHaveLength(4);
    expect(result.current.search("   ")).toHaveLength(4);
    rerender({ sessions: SESSIONS, providerFilter: "all" });
    expect(result.current.search("")).toHaveLength(SESSIONS.length);
    rerender({ sessions: SESSIONS, providerFilter: "codex" });
    result.current.search("");
    expect(indexConstructor).not.toHaveBeenCalled();

    expect(ids(result.current.search("deploy"))).toContain("x-1");
    expect(indexConstructor).toHaveBeenCalledTimes(1);
  });

  it("does not rebuild the index when the provider filter changes", () => {
    const { result, rerender } = renderSearch(SESSIONS, "all");

    result.current.search("deploy");
    result.current.search("fix");
    expect(indexConstructor).toHaveBeenCalledTimes(1);

    rerender({ sessions: SESSIONS, providerFilter: "claude" });
    result.current.search("deploy");
    rerender({ sessions: SESSIONS, providerFilter: "gemini" });
    result.current.search("deploy");
    rerender({ sessions: SESSIONS, providerFilter: "all" });
    result.current.search("deploy");
    expect(indexConstructor).toHaveBeenCalledTimes(1);

    // A new sessions array (e.g. a refetch) is indexed again on the next query.
    const refetched = [...SESSIONS];
    rerender({ sessions: refetched, providerFilter: "all" });
    result.current.search("");
    expect(indexConstructor).toHaveBeenCalledTimes(1);
    result.current.search("deploy");
    result.current.search("deploy");
    expect(indexConstructor).toHaveBeenCalledTimes(2);
  });

  it("filters search hits by provider in index order", async () => {
    const { result, rerender } = renderSearch(SESSIONS, "all");

    for (const providerFilter of ["all", "claude", "codex", "gemini"]) {
      rerender({ sessions: SESSIONS, providerFilter });
      for (const query of ["deploy", "fix", "/work/api", "dep", " deploy "]) {
        const expected = await searchWithPerProviderIndex(
          SESSIONS,
          providerFilter,
          query,
        );
        expect(
          ids(result.current.search(query)),
          `${providerFilter} / ${JSON.stringify(query)}`,
        ).toEqual(ids(expected));
      }
    }

    rerender({ sessions: SESSIONS, providerFilter: "claude" });
    expect(ids(result.current.search("deploy"))).toEqual(
      expect.arrayContaining(["c-1", "c-2", "c-3", "c-4"]),
    );
    expect(
      result.current.search("deploy").every((s) => s.providerId === "claude"),
    ).toBe(true);
  });

  it("empty query returns provider sessions by recency", () => {
    const { result, rerender } = renderSearch(SESSIONS, "claude");

    expect(ids(result.current.search(""))).toEqual([
      "c-3",
      "c-1",
      "c-4",
      "c-2",
    ]);

    rerender({ sessions: SESSIONS, providerFilter: "all" });
    expect(ids(result.current.search(" "))).toEqual([
      "x-1",
      "c-3",
      "g-1",
      "g-2",
      "c-1",
      "c-4",
      "x-2",
      "x-3",
      "c-2",
    ]);
    // The input order is left untouched.
    expect(ids(SESSIONS)[0]).toBe("c-1");
  });
});
