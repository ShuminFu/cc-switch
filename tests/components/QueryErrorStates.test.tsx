// UX-01: a rejected query shows the error state with a retry button, never
// the view's empty state.
import { QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import type { ReactElement } from "react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { UsageHero } from "@/components/usage/UsageHero";
import { UsageTrendChart } from "@/components/usage/UsageTrendChart";
import { ModelStatsTable } from "@/components/usage/ModelStatsTable";
import { ProviderStatsTable } from "@/components/usage/ProviderStatsTable";
import { RequestLogTable } from "@/components/usage/RequestLogTable";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { ProfileManageDialog } from "@/components/profiles/ProfileManageDialog";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import { SessionManagerPage } from "@/components/sessions/SessionManagerPage";
import type { UsageRangeSelection } from "@/types/usage";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/components/sessions/SessionToc", () => ({
  SessionTocSidebar: () => null,
  SessionTocDialog: () => null,
}));

beforeAll(() => {
  // cmdk (ProfileSwitcher) scrolls the active item into view
  Element.prototype.scrollIntoView ??= vi.fn();
});

const range: UsageRangeSelection = { preset: "today" };

/** Make `command` fail; returns how many times it was called. */
function failCommand(command: string) {
  const calls = { count: 0 };
  server.use(
    http.post(`http://tauri.local/${command}`, () => {
      calls.count += 1;
      return new HttpResponse(`boom from ${command}`, { status: 500 });
    }),
  );
  return calls;
}

function renderView(ui: ReactElement) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      {ui}
    </QueryClientProvider>,
  );
}

async function expectErrorWithRetry(
  command: string,
  calls: { count: number },
  emptyText: string | RegExp,
) {
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("common.loadFailed");
  expect(alert).toHaveTextContent(`boom from ${command}`);
  expect(screen.queryByText(emptyText)).toBeNull();

  const before = calls.count;
  fireEvent.click(within(alert).getByRole("button", { name: "common.retry" }));
  await waitFor(() => expect(calls.count).toBeGreaterThan(before));
  expect(screen.queryByText(emptyText)).toBeNull();
}

describe("query failures render as errors, not as empty (UX-01)", () => {
  it("UsageHero", async () => {
    const calls = failCommand("get_usage_summary_by_app");
    renderView(<UsageHero range={range} refreshIntervalMs={0} />);
    await expectErrorWithRetry("get_usage_summary_by_app", calls, "$0.00");
  });

  it("UsageTrendChart", async () => {
    const calls = failCommand("get_usage_trends");
    renderView(
      <UsageTrendChart
        range={range}
        rangeLabel="today"
        refreshIntervalMs={0}
      />,
    );
    await expectErrorWithRetry("get_usage_trends", calls, "usage.noData");
  });

  it("ModelStatsTable", async () => {
    const calls = failCommand("get_model_stats");
    renderView(<ModelStatsTable range={range} refreshIntervalMs={0} />);
    await expectErrorWithRetry("get_model_stats", calls, "usage.noData");
  });

  it("ProviderStatsTable", async () => {
    const calls = failCommand("get_provider_stats");
    renderView(<ProviderStatsTable range={range} refreshIntervalMs={0} />);
    await expectErrorWithRetry("get_provider_stats", calls, "usage.noData");
  });

  it("RequestLogTable", async () => {
    const calls = failCommand("get_request_logs");
    renderView(
      <RequestLogTable
        range={range}
        rangeLabel="today"
        refreshIntervalMs={0}
      />,
    );
    await expectErrorWithRetry("get_request_logs", calls, "usage.noData");
  });

  it("ProfileSwitcher", async () => {
    const user = userEvent.setup();
    const calls = failCommand("list_profiles");
    renderView(<ProfileSwitcher activeApp="claude" />);
    await waitFor(() => expect(calls.count).toBeGreaterThan(0));
    await user.click(screen.getAllByRole("button")[0]);
    await expectErrorWithRetry("list_profiles", calls, "profiles.empty");
  });

  it("ProfileManageDialog", async () => {
    const calls = failCommand("list_profiles");
    renderView(<ProfileManageDialog isOpen onClose={vi.fn()} />);
    await expectErrorWithRetry("list_profiles", calls, "profiles.empty");
  });

  it("UnifiedMcpPanel", async () => {
    const calls = failCommand("get_mcp_servers");
    renderView(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    await expectErrorWithRetry(
      "get_mcp_servers",
      calls,
      "mcp.unifiedPanel.noServers",
    );
  });

  it("SessionManagerPage list", async () => {
    const calls = failCommand("list_sessions");
    renderView(<SessionManagerPage appId="claude" />);
    await expectErrorWithRetry(
      "list_sessions",
      calls,
      "sessionManager.noSessions",
    );
  });
});
