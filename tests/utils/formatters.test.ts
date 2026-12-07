import { describe, expect, it } from "vitest";
import { formatJSON, parseSmartMcpJson } from "@/utils/formatters";

describe("parseSmartMcpJson", () => {
  it("unwraps an mcpServers wrapper with exactly one entry", () => {
    const result = parseSmartMcpJson(
      '{"mcpServers":{"fetch":{"command":"uvx"}}}',
    );
    expect(result.id).toBe("fetch");
    expect(result.config).toEqual({ command: "uvx" });
    expect(result.formattedConfig).toBe('{\n  "command": "uvx"\n}');
    expect(result.wrapperError).toBeUndefined();
  });

  it("flags an mcpServers wrapper with two entries", () => {
    const text =
      '{"mcpServers":{"a":{"command":"x"},"b":{"url":"https://b.example"}}}';
    const result = parseSmartMcpJson(text);
    expect(result.wrapperError).toBe("notSingleServer");
    expect(result.id).toBeUndefined();
    expect(result.config).toEqual(JSON.parse(text));
  });

  it("flags an mcpServers wrapper with zero entries", () => {
    const result = parseSmartMcpJson('{"mcpServers":{}}');
    expect(result.wrapperError).toBe("notSingleServer");
    expect(result.id).toBeUndefined();
    expect(result.config).toEqual({ mcpServers: {} });
  });

  it("ignores sibling keys next to mcpServers", () => {
    const result = parseSmartMcpJson(
      '{"mcpServers":{"fetch":{"command":"uvx","args":["mcp-server-fetch"]}},"inputs":[]}',
    );
    expect(result.wrapperError).toBeUndefined();
    expect(result.id).toBe("fetch");
    expect(result.config).toEqual({
      command: "uvx",
      args: ["mcp-server-fetch"],
    });
  });

  it("unwraps an mcpServers key fragment", () => {
    const result = parseSmartMcpJson(
      '"mcpServers": {"fetch": {"command":"uvx"}}',
    );
    expect(result.id).toBe("fetch");
    expect(result.config).toEqual({ command: "uvx" });
  });

  it("keeps unwrapping a key fragment", () => {
    const result = parseSmartMcpJson('"fetch": {"command":"uvx"}');
    expect(result.id).toBe("fetch");
    expect(result.config).toEqual({ command: "uvx" });
    expect(result.wrapperError).toBeUndefined();
  });

  it("keeps unwrapping a single-key object", () => {
    const result = parseSmartMcpJson('{"fetch":{"command":"uvx"}}');
    expect(result.id).toBe("fetch");
    expect(result.config).toEqual({ command: "uvx" });
    expect(result.wrapperError).toBeUndefined();
  });

  it("returns a plain spec as is", () => {
    const result = parseSmartMcpJson(
      '{"type":"stdio","command":"npx","args":["-y","pkg"]}',
    );
    expect(result.id).toBeUndefined();
    expect(result.config).toEqual({
      type: "stdio",
      command: "npx",
      args: ["-y", "pkg"],
    });
    expect(result.wrapperError).toBeUndefined();
  });

  it("does not treat a non-object mcpServers value as a wrapper", () => {
    const result = parseSmartMcpJson('{"mcpServers":["a"],"command":"x"}');
    expect(result.wrapperError).toBeUndefined();
    expect(result.id).toBeUndefined();
    expect(result.config).toEqual({ mcpServers: ["a"], command: "x" });
  });

  it("returns an empty config for an empty string", () => {
    expect(parseSmartMcpJson("")).toEqual({ config: {}, formattedConfig: "" });
    expect(parseSmartMcpJson("   \n ")).toEqual({
      config: {},
      formattedConfig: "",
    });
  });

  it("throws on invalid JSON", () => {
    expect(() => parseSmartMcpJson("{not json")).toThrow();
    expect(() => parseSmartMcpJson('{"mcpServers":')).toThrow();
  });
});

describe("formatJSON", () => {
  it("pretty-prints with two-space indentation", () => {
    expect(formatJSON('{"a":1}')).toBe('{\n  "a": 1\n}');
  });

  it("returns an empty string for blank input", () => {
    expect(formatJSON("  ")).toBe("");
  });
});
