import { describe, expect, it } from "vitest";
import {
  GlobalSearchIndex,
  mergeSessionHits,
  type SearchDocument,
} from "@/lib/search/globalSearch";
import {
  mcpDocuments,
  promptDocuments,
  providerDocuments,
  sessionDocuments,
  skillDocuments,
} from "@/components/palette/useGlobalSearch";
import type { SessionMeta } from "@/types";

const t = ((key: string) => key) as never;

const makeSessions = (count: number): SessionMeta[] =>
  Array.from({ length: count }, (_, i) => ({
    providerId: ["claude", "codex", "gemini"][i % 3],
    sessionId: `session-${i}`,
    title: `Refactor module ${i} ${i % 97 === 0 ? "kubernetes" : "billing"}`,
    summary: `Worked on feature ${i} in the ${i % 2 ? "api" : "web"} package`,
    projectDir: `/home/dev/project-${i % 50}`,
    sourcePath: `/home/dev/.sessions/${i}.jsonl`,
    lastActiveAt: 1_700_000_000_000 + i,
  }));

describe("GlobalSearchIndex (CCS-726)", () => {
  it("groups matches by type", () => {
    const index = new GlobalSearchIndex([
      ...providerDocuments(t, "claude", {
        a: { id: "a", name: "Anthropic Direct", settingsConfig: {} },
      } as never),
      ...promptDocuments(t, "codex", {
        p: {
          id: "p",
          name: "Reviewer",
          content: "Review anthropic code",
          enabled: true,
        },
      }),
      ...skillDocuments([
        {
          id: "s",
          name: "pdf",
          description: "Anthropic PDF skill",
          directory: "pdf",
          apps: {} as never,
          installedAt: 0,
          updatedAt: 0,
        },
      ]),
      ...mcpDocuments({
        m: {
          id: "m",
          name: "filesystem",
          server: {} as never,
          apps: {} as never,
        },
      }),
      ...sessionDocuments(t, makeSessions(3)),
    ]);

    const results = index.search("anthropic");
    expect(results.provider?.map((d) => d.id)).toEqual(["claude:a"]);
    expect(results.prompt?.map((d) => d.id)).toEqual(["codex:p"]);
    expect(results.skill?.map((d) => d.id)).toEqual(["s"]);
    expect(results.mcp).toBeUndefined();
    expect(index.search("filesystem").mcp?.[0].title).toBe("filesystem");
    expect(index.search("refactor").session).toHaveLength(3);
    expect(index.search("  ")).toEqual({});
  });

  it("merges backend transcript hits after metadata matches", () => {
    const meta: SearchDocument = {
      type: "session",
      id: "a",
      title: "A",
      data: null,
    };
    const merged = mergeSessionHits({ session: [meta] }, [
      { type: "session", id: "a", title: "A", preview: "snippet", data: null },
      { type: "session", id: "b", title: "B", data: null },
    ]);
    expect(merged.session?.map((d) => d.id)).toEqual(["a", "b"]);
    expect(merged.session?.[0].preview).toBe("snippet");
  });

  it("answers in under 100 ms with 10k sessions", () => {
    const sessions = makeSessions(10_000);
    const buildStart = performance.now();
    const index = new GlobalSearchIndex(sessionDocuments(t, sessions));
    const buildMs = performance.now() - buildStart;
    expect(index.size("session")).toBe(10_000);

    const queries = [
      "kubernetes",
      "billing",
      "project-42",
      "api package",
      "ref",
    ];
    const timings = queries.map((query) => {
      const start = performance.now();
      const results = index.search(query, 8);
      const elapsed = performance.now() - start;
      expect(results.session?.length ?? 0).toBeGreaterThan(0);
      return elapsed;
    });
    // Each query, not only the average, must stay under the budget.
    for (const ms of timings) expect(ms).toBeLessThan(100);
    // Building is a one-off when the palette opens; keep it reasonable too.
    expect(buildMs).toBeLessThan(5000);
  });
});
