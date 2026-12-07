import { describe, expect, it } from "vitest";
import { detectMcpServerIds } from "@/utils/mcpJsonImport";

describe("detectMcpServerIds", () => {
  it("reads ids from an mcpServers block and ignores other top-level keys", () => {
    const text = JSON.stringify({
      globalShortcut: "Ctrl+Space",
      mcpServers: {
        fetch: { command: "uvx", args: ["mcp-server-fetch"] },
        remote: { type: "http", url: "https://mcp.example.com/mcp" },
      },
    });
    expect(detectMcpServerIds(text)).toEqual({ ids: ["fetch", "remote"] });
  });

  it("accepts a bare map whose values all look like server specs", () => {
    const text = `{
      "a": { "command": "npx" },
      "b": { "url": "https://x/mcp" },
      "c": { "type": "sse", "url": "https://x/sse" }
    }`;
    expect(detectMcpServerIds(text)).toEqual({ ids: ["a", "b", "c"] });
  });

  it("accepts id fragments without braces, including a trailing comma", () => {
    expect(detectMcpServerIds('  "fetch": { "command": "uvx" },\n')).toEqual({
      ids: ["fetch"],
    });
    expect(
      detectMcpServerIds(
        '"a": { "command": "x" }, "b": { "url": "https://y" }',
      ),
    ).toEqual({ ids: ["a", "b"] });
  });

  it("reports invalid JSON", () => {
    expect(detectMcpServerIds("{ not json")).toEqual({ error: "invalidJson" });
    expect(detectMcpServerIds('"a": {')).toEqual({ error: "invalidJson" });
    expect(detectMcpServerIds('"just a string"')).toEqual({
      error: "invalidJson",
    });
  });

  it("reports non-server JSON and empty input as noServers", () => {
    for (const text of [
      "",
      "   ",
      "[1, 2]",
      "42",
      "{}",
      '{ "command": "npx", "args": [] }',
      '{ "a": { "foo": 1 } }',
      '{ "a": { "command": "x" }, "b": "not an object" }',
      '{ "mcpServers": {} }',
      '{ "mcpServers": [] }',
    ]) {
      expect(detectMcpServerIds(text), text).toEqual({ error: "noServers" });
    }
  });
});
