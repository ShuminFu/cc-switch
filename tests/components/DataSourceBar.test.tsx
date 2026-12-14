import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { DataSourceBar } from "@/components/usage/DataSourceBar";

const usageApiMock = vi.hoisted(() => ({
  getDataSourceBreakdown: vi.fn(),
  syncSessionUsage: vi.fn(),
}));

vi.mock("@/lib/api/usage", () => ({ usageApi: usageApiMock }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue ?? key,
  }),
}));

const renderBar = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <DataSourceBar refreshIntervalMs={0} />
    </QueryClientProvider>,
  );
};

describe("DataSourceBar", () => {
  beforeEach(() => {
    Object.values(usageApiMock).forEach((fn) => fn.mockReset());
  });

  it("lists data sources with their request counts", async () => {
    usageApiMock.getDataSourceBreakdown.mockResolvedValue([
      { dataSource: "proxy", requestCount: 12, totalCostUsd: "1" },
      { dataSource: "pi_session", requestCount: 3, totalCostUsd: "0.5" },
    ]);
    renderBar();

    await waitFor(() => expect(screen.getByText("proxy")).toBeInTheDocument());
    expect(screen.getByText("pi_session")).toBeInTheDocument();
    expect(screen.getByText("12")).toBeInTheDocument();
    // Session scanning is owned by the dashboard's session sync panel.
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(usageApiMock.syncSessionUsage).not.toHaveBeenCalled();
  });

  it("renders nothing when there is no usage data yet", async () => {
    usageApiMock.getDataSourceBreakdown.mockResolvedValue([]);
    const { container } = render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <DataSourceBar refreshIntervalMs={0} />
      </QueryClientProvider>,
    );
    await waitFor(() =>
      expect(usageApiMock.getDataSourceBreakdown).toHaveBeenCalled(),
    );
    expect(container).toBeEmptyDOMElement();
  });
});
