import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const proxyMock = vi.hoisted(() => ({
  getProxyMetrics: vi.fn(),
  getRequestInspectorEnabled: vi.fn(),
  setRequestInspectorEnabled: vi.fn(),
  listInspectedRequests: vi.fn(),
  getInspectedRequest: vi.fn(),
  clearInspectedRequests: vi.fn(),
  exportInspectedRequests: vi.fn(),
}));
const usageMock = vi.hoisted(() => ({ useRequestDetail: vi.fn() }));
const clipboardMock = vi.hoisted(() => ({ copyText: vi.fn() }));

vi.mock("@/lib/api/proxy", () => ({ proxyApi: proxyMock }));
vi.mock("@/lib/query/usage", () => usageMock);
vi.mock("@/lib/clipboard", () => clipboardMock);

import {
  ProxyMetricsCard,
  ttfbBucketLabel,
} from "@/components/proxy/ProxyMetricsCard";
import {
  RequestInspector,
  formatCapturedBody,
} from "@/components/proxy/RequestInspector";
import { RequestDetailPanel } from "@/components/usage/RequestDetailPanel";

function wrap(children: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  );
}

beforeEach(() => {
  for (const fn of Object.values(proxyMock)) fn.mockReset();
  usageMock.useRequestDetail.mockReset();
  clipboardMock.copyText.mockReset().mockResolvedValue(undefined);
});

describe("ProxyMetricsCard (CCS-308)", () => {
  it("labels histogram buckets", () => {
    expect(ttfbBucketLabel([500, 3], 100)).toBe("≤ 500 ms");
    expect(ttfbBucketLabel([null, 1], 10000)).toBe("> 10000 ms");
  });

  it("shows counters and the TTFB histogram while running", async () => {
    proxyMock.getProxyMetrics.mockResolvedValue({
      requests: 12,
      attempts: 15,
      failovers: 2,
      breakerOpened: 1,
      streamFailures: 0,
      upstreamErrors: 3,
      ttfbHistogram: [
        [500, 8],
        [null, 4],
      ],
    });
    wrap(<ProxyMetricsCard isRunning />);
    expect(await screen.findByTestId("proxy-metrics")).toBeInTheDocument();
    expect(screen.getByText("12")).toBeInTheDocument();
    expect(screen.getByLabelText("≤ 500 ms: 8")).toBeInTheDocument();
    expect(screen.getByLabelText("> 500 ms: 4")).toBeInTheDocument();
  });

  it("does not poll while the proxy is stopped", () => {
    wrap(<ProxyMetricsCard isRunning={false} />);
    expect(proxyMock.getProxyMetrics).not.toHaveBeenCalled();
    expect(screen.queryByTestId("proxy-metrics")).toBeNull();
  });
});

describe("RequestInspector (CCS-309)", () => {
  it("pretty-prints JSON bodies only", () => {
    expect(formatCapturedBody('{"a":1}')).toBe('{\n  "a": 1\n}');
    expect(formatCapturedBody("data: x")).toBe("data: x");
  });

  it("is off by default and enables capture on toggle", async () => {
    proxyMock.getRequestInspectorEnabled.mockResolvedValue(false);
    proxyMock.setRequestInspectorEnabled.mockResolvedValue(true);
    proxyMock.listInspectedRequests.mockResolvedValue([]);
    wrap(<RequestInspector />);

    const toggle = await screen.findByRole("switch");
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(proxyMock.listInspectedRequests).not.toHaveBeenCalled();

    fireEvent.click(toggle);
    await waitFor(() =>
      expect(proxyMock.setRequestInspectorEnabled).toHaveBeenCalledWith(true),
    );
    expect(
      await screen.findByText("proxy.inspector.empty"),
    ).toBeInTheDocument();
  });

  it("lists captured requests and shows the four phases", async () => {
    proxyMock.getRequestInspectorEnabled.mockResolvedValue(true);
    proxyMock.listInspectedRequests.mockResolvedValue([
      {
        traceId: "t1",
        startedAt: Date.now(),
        method: "POST",
        path: "/v1/messages",
        status: 200,
      },
    ]);
    proxyMock.getInspectedRequest.mockResolvedValue({
      traceId: "t1",
      startedAt: Date.now(),
      clientRequest: {
        method: "POST",
        url: "/v1/messages",
        headers: [["content-type", "application/json"]],
        body: '{"model":"x"}',
        truncated: false,
      },
      upstreamRequest: null,
      upstreamStream: null,
      clientResponse: null,
    });
    wrap(<RequestInspector />);

    fireEvent.click(await screen.findByText("/v1/messages"));
    await waitFor(() =>
      expect(proxyMock.getInspectedRequest).toHaveBeenCalledWith("t1"),
    );
    for (const phase of [
      "clientRequest",
      "upstreamRequest",
      "upstreamStream",
      "clientResponse",
    ]) {
      expect(
        await screen.findByText(`proxy.inspector.phase.${phase}`),
      ).toBeInTheDocument();
    }
    expect(screen.getByText("content-type")).toBeInTheDocument();
    expect(screen.getByText(/"model": "x"/)).toBeInTheDocument();
  });

  it("clears captured requests", async () => {
    proxyMock.getRequestInspectorEnabled.mockResolvedValue(true);
    proxyMock.listInspectedRequests.mockResolvedValue([
      { traceId: "t1", startedAt: 0, path: "/p" },
    ]);
    proxyMock.clearInspectedRequests.mockResolvedValue(undefined);
    wrap(<RequestInspector />);
    fireEvent.click(await screen.findByText("proxy.inspector.clear"));
    await waitFor(() =>
      expect(proxyMock.clearInspectedRequests).toHaveBeenCalled(),
    );
  });
});

describe("RequestDetailPanel trace ID (CCS-308)", () => {
  const request = {
    requestId: "r1",
    providerId: "p",
    appType: "claude",
    model: "m",
    costMultiplier: "1",
    inputTokens: 1,
    outputTokens: 1,
    cacheReadTokens: 0,
    cacheCreationTokens: 0,
    inputCostUsd: "0",
    outputCostUsd: "0",
    cacheReadCostUsd: "0",
    cacheCreationCostUsd: "0",
    totalCostUsd: "0",
    isStreaming: false,
    latencyMs: 1,
    statusCode: 200,
    createdAt: 0,
  };

  it("shows and copies the trace ID", async () => {
    usageMock.useRequestDetail.mockReturnValue({
      data: { ...request, traceId: "abc123" },
      isLoading: false,
    });
    wrap(<RequestDetailPanel requestId="r1" onClose={vi.fn()} />);
    expect(screen.getByTestId("request-trace-id")).toHaveTextContent("abc123");
    expect(screen.getByText("usage.traceIdHint")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "usage.copyTraceId" }));
    await waitFor(() =>
      expect(clipboardMock.copyText).toHaveBeenCalledWith("abc123"),
    );
  });

  it("hides the row for older logs without a trace ID", () => {
    usageMock.useRequestDetail.mockReturnValue({
      data: request,
      isLoading: false,
    });
    wrap(<RequestDetailPanel requestId="r1" onClose={vi.fn()} />);
    expect(screen.queryByTestId("request-trace-id")).toBeNull();
    expect(screen.queryByTestId("routing-explanation")).toBeNull();
  });

  it("shows the stored routing explanation (CCS-1306)", async () => {
    usageMock.useRequestDetail.mockReturnValue({
      data: {
        ...request,
        routingExplanation: "routed to B because rule 1 'large'",
      },
      isLoading: false,
    });
    wrap(<RequestDetailPanel requestId="r1" onClose={vi.fn()} />);
    expect(await screen.findByTestId("routing-explanation")).toHaveTextContent(
      "routed to B because rule 1 'large'",
    );
  });
});
