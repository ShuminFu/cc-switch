import { describe, expect, it } from "vitest";
import {
  buildSearchIndex,
  parseQuery,
  search,
  type SearchItem,
  type SearchKind,
} from "@/lib/globalSearch";

const items: SearchItem[] = [
  {
    kind: "provider",
    id: "p1",
    app: "claude",
    title: "Anthropic Relay",
    tags: ["work"],
  },
  {
    kind: "provider",
    id: "p2",
    app: "codex",
    title: "OpenAI Direct",
    subtitle: "relay backup",
    tags: ["cheap", "Work"],
  },
  {
    kind: "mcp",
    id: "fs",
    title: "filesystem",
    subtitle: "local files",
    tags: ["local"],
  },
  {
    kind: "skill",
    id: "owner/repo:docs",
    title: "Docs writer",
    tags: ["work"],
  },
  { kind: "prompt", id: "pr1", app: "claude", title: "Reviewer", tags: [] },
];

describe("UX-06 global search", () => {
  const index = buildSearchIndex(items);

  it("parses #tags and words", () => {
    expect(parseQuery("  Relay #Work  x ")).toEqual({
      terms: ["relay", "x"],
      tags: ["work"],
    });
  });

  it("matches across kinds and ranks title prefixes first", () => {
    const results = search(index, "relay");
    expect(results.map((r) => r.id)).toEqual(["p1", "p2"]);
  });

  it("filters by tag case-insensitively, alone or with words", () => {
    expect(
      search(index, "#work")
        .map((r) => r.id)
        .sort(),
    ).toEqual(["owner/repo:docs", "p1", "p2"]);
    expect(search(index, "#work #cheap").map((r) => r.id)).toEqual(["p2"]);
    expect(search(index, "docs", { extraTags: ["WORK"] })[0].id).toBe(
      "owner/repo:docs",
    );
    expect(search(index, "", { extraTags: ["local"] })[0].id).toBe("fs");
  });

  it("returns nothing for an empty query and respects kinds", () => {
    expect(search(index, "   ")).toEqual([]);
    expect(
      search(index, "#work", { kinds: ["skill"] }).map((r) => r.kind),
    ).toEqual(["skill"]);
  });

  it("lists every tag once", () => {
    expect(index.allTags).toEqual(["cheap", "local", "work"]);
  });

  it("answers in < 50 ms for 1,000 items (benchmark)", () => {
    const kinds: SearchKind[] = ["provider", "mcp", "skill", "prompt"];
    const big: SearchItem[] = Array.from({ length: 1000 }, (_, i) => ({
      kind: kinds[i % 4],
      id: `item-${i}`,
      app: i % 2 ? "claude" : "codex",
      title: `Item ${i} ${["relay", "direct", "proxy", "mirror"][i % 4]}`,
      subtitle: `https://api-${i}.example.com/v1 some longer description text`,
      tags: [`t${i % 10}`, i % 3 ? "work" : "home"],
    }));
    const bigIndex = buildSearchIndex(big);
    const queries = [
      "relay",
      "item 99",
      "#work proxy",
      "example.com",
      "zzz",
      "#t3",
    ];
    // Warm up, then take the slowest of several runs.
    queries.forEach((q) => search(bigIndex, q));
    let worst = 0;
    for (let round = 0; round < 5; round++) {
      for (const q of queries) {
        const start = performance.now();
        search(bigIndex, q);
        worst = Math.max(worst, performance.now() - start);
      }
    }
    expect(worst).toBeLessThan(50);
    expect(search(bigIndex, "#work proxy").length).toBeGreaterThan(0);
  });
});
