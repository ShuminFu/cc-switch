import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useEnLocale } from "../utils/enLocale";
import { createTestQueryClient } from "../utils/testQueryClient";

const apiMock = vi.hoisted(() => ({
  getHealth: vi.fn(),
  checkHealth: vi.fn(),
  approveServer: vi.fn(),
}));
vi.mock("@/lib/api/mcp", () => ({ mcpApi: apiMock }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => undefined)),
}));

import { McpHealthBadge } from "@/components/mcp/McpHealth";

useEnLocale([
  "mcpHealth.approve",
  "mcpHealth.status.unapproved",
  "mcpHealth.unchecked",
]);

function renderBadge(pendingApproval: boolean) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <McpHealthBadge serverId="dl" pendingApproval={pendingApproval} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  for (const fn of Object.values(apiMock)) fn.mockReset();
  apiMock.getHealth.mockResolvedValue({});
  apiMock.checkHealth.mockResolvedValue({
    serverId: "dl",
    status: "healthy",
    latencyMs: 1,
  });
});

describe("McpHealthBadge pending approval (CCS-903)", () => {
  it("shows the pending state before any health check and approves", async () => {
    apiMock.approveServer.mockResolvedValue(true);
    renderBadge(true);
    expect(screen.getByText("Needs approval")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Approve/ }));
    await waitFor(() =>
      expect(apiMock.approveServer).toHaveBeenCalledWith("dl"),
    );
  });

  it("shows the health badge for approved servers", () => {
    renderBadge(false);
    expect(screen.queryByText("Needs approval")).not.toBeInTheDocument();
    expect(screen.getByText("Not checked")).toBeInTheDocument();
  });
});
