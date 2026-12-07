import { describe, expect, it } from "vitest";
import { matchesQuery, matchesTerms, parseQueryTerms } from "@/lib/listFilter";

describe("listFilter", () => {
  it("parses a query into lower-cased whitespace-separated terms", () => {
    expect(parseQueryTerms("  GitHub   MCP\tServer ")).toEqual([
      "github",
      "mcp",
      "server",
    ]);
    expect(parseQueryTerms("")).toEqual([]);
    expect(parseQueryTerms("   ")).toEqual([]);
  });

  it("requires every term to occur in the haystack", () => {
    expect(matchesTerms("github mcp", ["git", "mcp"])).toBe(true);
    expect(matchesTerms("github mcp", ["git", "lab"])).toBe(false);
    expect(matchesTerms("anything", [])).toBe(true);
  });

  it("ANDs the terms across fields", () => {
    expect(matchesQuery(["GitHub MCP", undefined], "git hub")).toBe(true);
    expect(matchesQuery(["GitHub", "npx server"], "github npx")).toBe(true);
    expect(matchesQuery(["GitHub"], "gitlab")).toBe(false);
    expect(matchesQuery(["GitHub", "npx"], "github uvx")).toBe(false);
  });

  it("matches case-insensitively", () => {
    expect(matchesQuery(["fetch"], "FETCH")).toBe(true);
    expect(matchesQuery(["FileSystem"], "filesystem")).toBe(true);
  });

  it("skips null and undefined fields", () => {
    expect(matchesQuery([null, undefined, "memory"], "mem")).toBe(true);
    expect(matchesQuery([null, undefined], "null")).toBe(false);
    expect(matchesQuery([null, undefined], "undefined")).toBe(false);
  });

  it("does not match a term across two fields", () => {
    expect(matchesQuery(["git", "hub"], "github")).toBe(false);
  });

  it("matches CJK substrings", () => {
    expect(matchesQuery(["网页抓取工具"], "抓取")).toBe(true);
    expect(matchesQuery(["网页抓取工具"], "数据库")).toBe(false);
  });

  it("matches everything for a blank query", () => {
    expect(matchesQuery([], "")).toBe(true);
    expect(matchesQuery(["anything"], "   ")).toBe(true);
    expect(matchesQuery([undefined], "")).toBe(true);
  });
});
