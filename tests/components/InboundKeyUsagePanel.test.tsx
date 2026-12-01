import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UsageRangeSelection } from "@/types/usage";

const statsMock = vi.hoisted(() => vi.fn());
const logTableProps = vi.hoisted(() => vi.fn());
const exportProps = vi.hoisted(() => vi.fn());

vi.mock("@/lib/query/usage", () => ({
  useInboundKeyStats: (...args: unknown[]) => statsMock(...args),
}));
vi.mock("@/components/usage/RequestLogTable", () => ({
  RequestLogTable: (props: unknown) => {
    logTableProps(props);
    return <div data-testid="log-table" />;
  },
}));
vi.mock("@/components/usage/UsageExportMenu", () => ({
  UsageExportMenu: (props: unknown) => {
    exportProps(props);
    return <div data-testid="export-menu" />;
  },
}));

import InboundKeyUsagePanel from "@/components/usage/InboundKeyUsagePanel";

const range: UsageRangeSelection = { preset: "today" };

describe("per-key usage (CCS-1309)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    statsMock.mockReturnValue({
      isLoading: false,
      data: [
        {
          keyId: "k1",
          keyName: "Laptop",
          requestCount: 3,
          totalTokens: 120,
          totalCost: "0.500000",
        },
        {
          keyId: "deadbeef-0000",
          keyName: null,
          requestCount: 1,
          totalTokens: 10,
          totalCost: "0.010000",
        },
      ],
    });
  });

  it("lists usage per key and filters the logs and export by a key", () => {
    render(
      <InboundKeyUsagePanel
        range={range}
        rangeLabel="Today"
        appType="claude"
        refreshIntervalMs={0}
      />,
    );
    expect(statsMock).toHaveBeenCalledWith(
      range,
      { appType: "claude" },
      expect.anything(),
    );
    expect(screen.getByText("Laptop")).toBeInTheDocument();
    expect(screen.getByText("usage.keyUsage.deletedKey")).toBeInTheDocument();
    expect(screen.queryByTestId("log-table")).not.toBeInTheDocument();

    fireEvent.click(screen.getByText("Laptop"));
    expect(screen.getByTestId("log-table")).toBeInTheDocument();
    expect(logTableProps).toHaveBeenLastCalledWith(
      expect.objectContaining({ inboundKeyId: "k1" }),
    );
    expect(exportProps).toHaveBeenLastCalledWith(
      expect.objectContaining({ inboundKeyId: "k1", appType: "claude" }),
    );

    fireEvent.click(screen.getByText("usage.keyUsage.clear"));
    expect(screen.queryByTestId("log-table")).not.toBeInTheDocument();
  });

  it("says when no key was used", () => {
    statsMock.mockReturnValue({ isLoading: false, data: [] });
    render(
      <InboundKeyUsagePanel
        range={range}
        rangeLabel="Today"
        refreshIntervalMs={0}
      />,
    );
    expect(screen.getByText("usage.keyUsage.empty")).toBeInTheDocument();
  });
});
