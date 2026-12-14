import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import CopilotQuotaFooter from "@/components/CopilotQuotaFooter";
import { KEEP_LAST_GOOD_MS } from "@/lib/query/queries";

const copilotGetUsageMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api/copilot", () => ({
  copilotGetUsage: (...args: unknown[]) => copilotGetUsageMock(...args),
  copilotGetUsageForAccount: (...args: unknown[]) =>
    copilotGetUsageMock(...args),
}));

const usage = (remaining: number) => ({
  copilot_plan: "copilot_pro",
  quota_reset_date: "2099-01-01T00:00:00Z",
  quota_snapshots: {
    premium_interactions: { entitlement: 100, remaining },
  },
});

const renderFooter = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retryDelay: 0 } },
  });
  return render(
    <QueryClientProvider client={client}>
      <CopilotQuotaFooter />
    </QueryClientProvider>,
  );
};

const refreshButton = () => screen.getByTitle("subscription.refresh");

describe("CopilotQuotaFooter (CCS-174)", () => {
  beforeEach(() => {
    copilotGetUsageMock.mockReset();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders plan and utilization on success", async () => {
    copilotGetUsageMock.mockResolvedValue(usage(25));
    renderFooter();

    expect(await screen.findByText("copilot_pro")).toBeInTheDocument();
    expect(screen.getByText(/75/)).toBeInTheDocument();
  });

  it("shows the error and a working refresh button when the first query rejects", async () => {
    copilotGetUsageMock.mockRejectedValue("GitHub token expired");
    renderFooter();

    expect(await screen.findByText("GitHub token expired")).toBeInTheDocument();
    const callsBefore = copilotGetUsageMock.mock.calls.length;

    copilotGetUsageMock.mockResolvedValue(usage(50));
    fireEvent.click(refreshButton());

    expect(await screen.findByText("copilot_pro")).toBeInTheDocument();
    expect(copilotGetUsageMock.mock.calls.length).toBeGreaterThan(callsBefore);
  });

  it("keeps a stale success only within the keep-last-good window", async () => {
    const start = Date.now();
    const nowSpy = vi.spyOn(Date, "now").mockReturnValue(start);
    copilotGetUsageMock.mockResolvedValue(usage(25));
    renderFooter();
    expect(await screen.findByText("copilot_pro")).toBeInTheDocument();

    // Fails inside the window: the last good value stays on screen.
    copilotGetUsageMock.mockRejectedValue("network down");
    nowSpy.mockReturnValue(start + 60_000);
    fireEvent.click(refreshButton());
    await waitFor(() =>
      expect(copilotGetUsageMock.mock.calls.length).toBeGreaterThanOrEqual(3),
    );
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(screen.getByText("copilot_pro")).toBeInTheDocument();
    expect(screen.queryByText("network down")).not.toBeInTheDocument();

    // Past the window: the failure state replaces the stale value.
    nowSpy.mockReturnValue(start + KEEP_LAST_GOOD_MS + 60_000);
    fireEvent.click(refreshButton());
    expect(await screen.findByText("network down")).toBeInTheDocument();
    expect(screen.queryByText("copilot_pro")).not.toBeInTheDocument();
  });
});
