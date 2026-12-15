import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse, type JsonBodyType } from "msw";
import type { ReactElement } from "react";
import { describe, expect, it } from "vitest";
import { ModelStatsTable } from "@/components/usage/ModelStatsTable";
import { ProviderStatsTable } from "@/components/usage/ProviderStatsTable";
import { RequestLogTable } from "@/components/usage/RequestLogTable";
import { UsageHero } from "@/components/usage/UsageHero";
import { UsageTrendChart } from "@/components/usage/UsageTrendChart";
import type { UsageRangeSelection } from "@/types/usage";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-288: a failed usage query shows an error with Retry, not the zeros or
 * "no data" of a quiet period.
 */

const range: UsageRangeSelection = { preset: "today" };

const widgets: Array<{
  name: string;
  command: string;
  emptyResult: JsonBodyType;
  element: ReactElement;
}> = [
  {
    name: "RequestLogTable",
    command: "get_request_logs",
    emptyResult: { data: [], total: 0, page: 0, pageSize: 20 },
    element: (
      <RequestLogTable range={range} rangeLabel="Today" refreshIntervalMs={0} />
    ),
  },
  {
    name: "ModelStatsTable",
    command: "get_model_stats",
    emptyResult: [],
    element: <ModelStatsTable range={range} refreshIntervalMs={0} />,
  },
  {
    name: "ProviderStatsTable",
    command: "get_provider_stats",
    emptyResult: [],
    element: <ProviderStatsTable range={range} refreshIntervalMs={0} />,
  },
  {
    name: "UsageHero",
    command: "get_usage_summary_by_app",
    emptyResult: [],
    element: <UsageHero range={range} refreshIntervalMs={0} />,
  },
  {
    name: "UsageTrendChart",
    command: "get_usage_trends",
    emptyResult: [],
    element: (
      <UsageTrendChart range={range} rangeLabel="Today" refreshIntervalMs={0} />
    ),
  },
];

describe("usage widgets show load errors (CCS-288)", () => {
  it.each(widgets)(
    "$name shows the error with Retry when $command fails",
    async ({ command, emptyResult, element }) => {
      let failure: string | null = "database is locked";
      server.use(
        http.post(`${TAURI_ENDPOINT}/${command}`, () =>
          failure
            ? HttpResponse.text(failure, { status: 500 })
            : HttpResponse.json(emptyResult),
        ),
      );
      render(
        <QueryClientProvider client={createTestQueryClient()}>
          {element}
        </QueryClientProvider>,
      );
      const user = userEvent.setup();

      const alert = await screen.findByRole("alert");
      expect(alert).toHaveTextContent("usage.loadFailed");
      expect(alert).toHaveTextContent("database is locked");
      expect(screen.queryByText("usage.noData")).not.toBeInTheDocument();

      failure = null;
      await user.click(
        within(alert).getByRole("button", { name: "common.retry" }),
      );

      await waitFor(() =>
        expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
      );
    },
  );
});
