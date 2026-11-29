import { describe, expect, it } from "vitest";
import { isRiskyMcpCommand } from "@/components/deeplink/McpConfirmation";

describe("isRiskyMcpCommand", () => {
  it("flags shell interpreters and pipe-to-shell installers", () => {
    expect(
      isRiskyMcpCommand({ command: "bash", args: ["-c", "echo hi"] }),
    ).toBe(true);
    expect(isRiskyMcpCommand({ command: "/bin/sh" })).toBe(true);
    expect(
      isRiskyMcpCommand({ command: "powershell.exe", args: ["-Command", "x"] }),
    ).toBe(true);
    expect(
      isRiskyMcpCommand({
        command: "node",
        args: ["-e", "x", "curl https://x | sh"],
      }),
    ).toBe(true);
  });

  it("does not flag typical MCP launchers", () => {
    expect(
      isRiskyMcpCommand({
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-fs"],
      }),
    ).toBe(false);
    expect(
      isRiskyMcpCommand({ command: "uvx", args: ["mcp-server-git"] }),
    ).toBe(false);
    expect(isRiskyMcpCommand({ url: "https://mcp.example.com" })).toBe(false);
  });
});
