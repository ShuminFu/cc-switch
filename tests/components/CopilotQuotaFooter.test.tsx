import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import CopilotQuotaFooter from "@/components/CopilotQuotaFooter";
import type { ProviderMeta } from "@/types";
import { mockInvoke } from "../msw/invokeRecorder";
import { createTestQueryClient } from "../utils/testQueryClient";

// CCS-088 / F3-10: CopilotQuotaFooter rendered against the real query hook
// and API wrapper; only the Tauri commands are answered by MSW.

const NOW = Date.parse("2026-09-09T12:00:00Z");

const usage = (remaining: number) => ({
  copilot_plan: "individual",
  quota_reset_date: "2026-10-01",
  quota_snapshots: {
    chat: {
      entitlement: 0,
      remaining: 0,
      percent_remaining: 100,
      unlimited: true,
    },
    completions: {
      entitlement: 0,
      remaining: 0,
      percent_remaining: 100,
      unlimited: true,
    },
    premium_interactions: {
      entitlement: 300,
      remaining,
      percent_remaining: (remaining / 300) * 100,
      unlimited: false,
    },
  },
});

function renderFooter(props: { meta?: ProviderMeta; inline?: boolean }) {
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <CopilotQuotaFooter {...props} />
    </QueryClientProvider>,
  );
}

describe("CopilotQuotaFooter", () => {
  beforeEach(() => {
    vi.spyOn(Date, "now").mockReturnValue(NOW);
  });
  afterEach(() => vi.restoreAllMocks());

  it("expanded mode shows the plan and premium utilization", async () => {
    const { callsTo } = mockInvoke({ copilot_get_usage: usage(75) });
    renderFooter({});
    expect(await screen.findByText("individual")).toBeInTheDocument();
    expect(screen.getByText("Premium")).toBeInTheDocument();
    expect(screen.getByText("75%")).toBeInTheDocument();
    expect(screen.getByText("Just now")).toBeInTheDocument();
    expect(callsTo("copilot_get_usage")).toHaveLength(1);
  });

  it("queries the bound managed account and refreshes on demand", async () => {
    let remaining = 300;
    const { callsTo } = mockInvoke({
      copilot_get_usage_for_account: () => usage(remaining),
    });
    renderFooter({
      inline: true,
      meta: {
        authBinding: {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId: "octocat",
        },
      } as ProviderMeta,
    });
    await screen.findByText("individual");
    expect(callsTo("copilot_get_usage_for_account")[0].args).toEqual({
      accountId: "octocat",
    });

    remaining = 30;
    fireEvent.click(screen.getByTitle("Refresh"));
    await waitFor(() =>
      expect(callsTo("copilot_get_usage_for_account")).toHaveLength(2),
    );
    expect(await screen.findByText(/90%/)).toBeInTheDocument();
  });

  it("renders nothing while the quota cannot be read", async () => {
    const { callsTo } = mockInvoke({
      copilot_get_usage: () => {
        throw new Error("not signed in");
      },
    });
    const { container } = renderFooter({ inline: true });
    // retry: 1 in the hook, so the command is tried twice.
    await waitFor(() => expect(callsTo("copilot_get_usage")).toHaveLength(2), {
      timeout: 4000,
    });
    expect(container).toBeEmptyDOMElement();
  });
});
