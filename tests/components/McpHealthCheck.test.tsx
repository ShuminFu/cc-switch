import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { McpHealthCheck } from "@/components/mcp/McpHealthCheck";

const m = vi.hoisted(() => ({ checkHealth: vi.fn() }));

vi.mock("@/lib/api/mcp", () => ({
  mcpApi: { checkHealth: m.checkHealth },
}));

const renderCheck = () =>
  render(
    <TooltipProvider>
      <McpHealthCheck serverId="fetch" />
    </TooltipProvider>,
  );

describe("McpHealthCheck (MCP-F1)", () => {
  beforeEach(() => {
    m.checkHealth.mockReset();
  });

  it("runs a check and shows status, latency and tool count", async () => {
    m.checkHealth.mockResolvedValue({
      status: "ok",
      transport: "stdio",
      latencyMs: 42,
      tools: [{ name: "fetch" }, { name: "head" }],
      toolsTruncated: false,
    });
    renderCheck();
    expect(screen.queryByTestId("mcp-health-badge")).toBeNull();

    fireEvent.click(screen.getByTitle("mcp.health.check"));
    await waitFor(() =>
      expect(screen.getByTestId("mcp-health-badge").textContent).toBe(
        "mcp.health.ok · mcp.health.latency · mcp.health.toolCount",
      ),
    );
    expect(m.checkHealth).toHaveBeenCalledWith("fetch");
  });

  it("shows a timeout status", async () => {
    m.checkHealth.mockResolvedValue({
      status: "timeout",
      transport: "stdio",
      tools: [],
      toolsTruncated: false,
      error: "no response within 20s",
    });
    renderCheck();
    fireEvent.click(screen.getByTitle("mcp.health.check"));
    await waitFor(() =>
      expect(screen.getByTestId("mcp-health-badge").textContent).toBe(
        "mcp.health.timeout",
      ),
    );
  });

  it("shows an error when the command itself fails", async () => {
    m.checkHealth.mockImplementation(async () => {
      throw new Error("not found");
    });
    renderCheck();
    fireEvent.click(screen.getByTitle("mcp.health.check"));
    await waitFor(() =>
      expect(screen.getByTestId("mcp-health-badge").textContent).toBe(
        "mcp.health.error",
      ),
    );
  });
});
