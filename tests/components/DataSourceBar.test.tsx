import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { DataSourceBar } from "@/components/usage/DataSourceBar";
import { mockInvoke } from "../msw/invokeRecorder";

// TEST-12: IPC-level mocks; the real usageApi wrapper runs.
const renderBar = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <DataSourceBar refreshIntervalMs={0} />
    </QueryClientProvider>,
  );
};

describe("DataSourceBar", () => {
  it("lists data sources with their request counts", async () => {
    const api = mockInvoke({
      get_usage_data_sources: [
        { dataSource: "proxy", requestCount: 12, totalCostUsd: "1" },
        { dataSource: "pi_session", requestCount: 3, totalCostUsd: "0.5" },
      ],
    });
    renderBar();

    await waitFor(() =>
      expect(screen.getByText("Routing")).toBeInTheDocument(),
    );
    expect(screen.getByText("Pi Session")).toBeInTheDocument();
    expect(screen.getByText("12")).toBeInTheDocument();
    // Session scanning is owned by the dashboard's session sync panel.
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(api.callsTo("sync_session_usage")).toHaveLength(0);
  });

  it("renders nothing when there is no usage data yet", async () => {
    const api = mockInvoke({ get_usage_data_sources: [] });
    const { container } = renderBar();
    await waitFor(() =>
      expect(api.callsTo("get_usage_data_sources")).toHaveLength(1),
    );
    expect(container).toBeEmptyDOMElement();
  });
});
