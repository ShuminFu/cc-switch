import { describe, expect, it } from "vitest";
import { parseSmartMcpJson } from "@/utils/formatters";

describe("parseSmartMcpJson", () => {
  it("unwraps a single server pasted inside mcpServers", () => {
    const r = parseSmartMcpJson(
      '{"mcpServers":{"fs":{"command":"npx","args":["-y","x"]}}}',
    );
    expect(r.id).toBe("fs");
    expect(r.config).toEqual({ command: "npx", args: ["-y", "x"] });
  });

  it("keeps the mcpServers wrapper when several servers are pasted", () => {
    const r = parseSmartMcpJson(
      '{"mcpServers":{"a":{"command":"a"},"b":{"command":"b"}}}',
    );
    expect(r.id).toBeUndefined();
    expect(r.config).toHaveProperty("mcpServers");
  });

  it("still unwraps a plain id → spec object", () => {
    const r = parseSmartMcpJson('{"my":{"type":"http","url":"https://x"}}');
    expect(r.id).toBe("my");
    expect(r.config).toEqual({ type: "http", url: "https://x" });
  });
});
