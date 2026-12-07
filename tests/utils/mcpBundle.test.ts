import { describe, expect, it } from "vitest";
import { isValidMcpServerId, parseMcpServersBundle } from "@/utils/mcpBundle";
import { checkMcpSpecShape } from "@/components/mcp/mcpSpecRules";

const ids = (text: string) =>
  parseMcpServersBundle(text).servers.map((entry) => entry.id);

describe("parseMcpServersBundle", () => {
  it("reads an mcpServers wrapper and ignores sibling keys", () => {
    const result = parseMcpServersBundle(
      JSON.stringify({
        mcpServers: {
          fetch: { command: "uvx", args: ["mcp-server-fetch"] },
          time: { command: "uvx", args: ["mcp-server-time"] },
          remote: { type: "http", url: "https://mcp.example.com" },
        },
        globalShortcut: "Ctrl+Space",
      }),
    );
    expect(result.error).toBeUndefined();
    expect(result.servers).toEqual([
      {
        id: "fetch",
        spec: { command: "uvx", args: ["mcp-server-fetch"] },
        hasInputPlaceholder: false,
      },
      {
        id: "time",
        spec: { command: "uvx", args: ["mcp-server-time"] },
        hasInputPlaceholder: false,
      },
      {
        id: "remote",
        spec: { type: "http", url: "https://mcp.example.com" },
        hasInputPlaceholder: false,
      },
    ]);
  });

  it("reads the VS Code servers form and ignores inputs", () => {
    const result = parseMcpServersBundle(
      JSON.stringify({
        inputs: [{ type: "promptString", id: "token", password: true }],
        servers: {
          github: {
            type: "http",
            url: "https://api.githubcopilot.com/mcp/",
            headers: { Authorization: "Bearer ${input:token}" },
          },
          memory: { command: "npx", args: ["-y", "@mcp/server-memory"] },
        },
      }),
    );
    expect(result.error).toBeUndefined();
    expect(result.servers.map((s) => s.id)).toEqual(["github", "memory"]);
    expect(result.servers.every((s) => !s.issue)).toBe(true);
  });

  it("flags ${input:} placeholders anywhere in the spec", () => {
    const result = parseMcpServersBundle(
      JSON.stringify({
        servers: {
          a: { command: "x", env: { TOKEN: "${input:token}" } },
          b: { command: "x", args: ["--key", "${input:key}"] },
          c: { command: "x", args: ["${env:HOME}"] },
        },
      }),
    );
    expect(result.servers.map((s) => s.hasInputPlaceholder)).toEqual([
      true,
      true,
      false,
    ]);
  });

  it("reads a bare map of id to spec", () => {
    expect(
      ids(
        JSON.stringify({
          fetch: { command: "uvx" },
          remote: { url: "https://x.example" },
          typed: { type: "sse", url: "https://y.example" },
        }),
      ),
    ).toEqual(["fetch", "remote", "typed"]);
  });

  it("rejects an object that is neither a wrapper nor a bare map", () => {
    // A single plain spec has no ids
    expect(parseMcpServersBundle('{"command":"uvx","args":[]}').error).toBe(
      "noServers",
    );
    // A map whose values are not all server specs
    expect(
      parseMcpServersBundle('{"fetch":{"command":"uvx"},"theme":{"dark":true}}')
        .error,
    ).toBe("noServers");
  });

  it("reads a single id fragment", () => {
    const result = parseMcpServersBundle('"fetch": {"command": "uvx"}');
    expect(result.error).toBeUndefined();
    expect(result.servers).toEqual([
      { id: "fetch", spec: { command: "uvx" }, hasInputPlaceholder: false },
    ]);
  });

  it("reports invalid JSON", () => {
    expect(parseMcpServersBundle("{ not json")).toEqual({
      servers: [],
      error: "invalidJson",
    });
  });

  it("reports arrays and other non-objects", () => {
    expect(parseMcpServersBundle('[{"command":"x"}]').error).toBe("notObject");
    expect(parseMcpServersBundle("42").error).toBe("notObject");
    expect(parseMcpServersBundle("null").error).toBe("notObject");
  });

  it("reports an empty map and empty input as noServers", () => {
    expect(parseMcpServersBundle('{"mcpServers":{}}').error).toBe("noServers");
    expect(parseMcpServersBundle('{"servers":{}}').error).toBe("noServers");
    expect(parseMcpServersBundle("{}").error).toBe("noServers");
    expect(parseMcpServersBundle("  ").error).toBe("noServers");
  });

  it("flags invalid ids without trimming them", () => {
    const longId = "a".repeat(129);
    const result = parseMcpServersBundle(
      JSON.stringify({
        mcpServers: {
          " padded": { command: "x" },
          "": { command: "x" },
          "bad\nid": { command: "x" },
          [longId]: { command: "x" },
          ["é".repeat(128)]: { command: "x" },
        },
      }),
    );
    expect(
      result.servers.map((s) => [s.id.length > 20 ? "long" : s.id, s.issue]),
    ).toEqual([
      [" padded", "invalidId"],
      ["", "invalidId"],
      ["bad\nid", "invalidId"],
      ["long", "invalidId"],
      ["long", undefined],
    ]);
  });

  it("keeps valid entries next to invalid ones", () => {
    const result = parseMcpServersBundle(
      JSON.stringify({
        mcpServers: {
          ok: { command: "uvx" },
          noCommand: { type: "stdio" },
          noUrl: { type: "http" },
          badType: { type: "websocket", url: "wss://x" },
          notObject: "uvx",
          alsoOk: { url: "https://x.example", type: "sse" },
        },
      }),
    );
    expect(result.error).toBeUndefined();
    expect(result.servers.map((s) => [s.id, s.issue])).toEqual([
      ["ok", undefined],
      ["noCommand", "commandRequired"],
      ["noUrl", "urlRequired"],
      ["badType", "invalidType"],
      ["notObject", "notObject"],
      ["alsoOk", undefined],
    ]);
  });
});

describe("isValidMcpServerId", () => {
  it("applies the backend deep-link id rules", () => {
    expect(isValidMcpServerId("fetch")).toBe(true);
    expect(isValidMcpServerId("my server")).toBe(true);
    expect(isValidMcpServerId("")).toBe(false);
    expect(isValidMcpServerId("x ")).toBe(false);
    expect(isValidMcpServerId("tab\there")).toBe(false);
    expect(isValidMcpServerId("a".repeat(128))).toBe(true);
    expect(isValidMcpServerId("a".repeat(129))).toBe(false);
  });
});

describe("checkMcpSpecShape", () => {
  it("mirrors the backend spec validation", () => {
    expect(checkMcpSpecShape({ command: "uvx" })).toBeNull();
    expect(checkMcpSpecShape({})).toBe("commandRequired");
    expect(checkMcpSpecShape({ type: "stdio", command: "  " })).toBe(
      "commandRequired",
    );
    expect(checkMcpSpecShape({ command: 42 })).toBe("commandRequired");
    expect(checkMcpSpecShape({ type: "http", url: "https://x" })).toBeNull();
    expect(checkMcpSpecShape({ type: "sse" })).toBe("urlRequired");
    expect(checkMcpSpecShape({ type: "ws", url: "wss://x" })).toBe(
      "invalidType",
    );
    // A non-string type is ignored by the backend and treated as stdio
    expect(checkMcpSpecShape({ type: 1, command: "uvx" })).toBeNull();
  });
});
