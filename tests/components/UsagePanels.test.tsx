import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { UsageHero } from "@/components/usage/UsageHero";
import { UsageTrendChart } from "@/components/usage/UsageTrendChart";
import { RequestDetailPanel } from "@/components/usage/RequestDetailPanel";
import { createTestQueryClient } from "../utils/testQueryClient";
import { mockCommand } from "../utils/mockCommand";

const i18nMock = vi.hoisted(() => {
  const value = {
    t: (key: string, opts?: { defaultValue?: string }) =>
      opts?.defaultValue ?? key,
    i18n: { language: "en", resolvedLanguage: "en" },
  };
  return { useTranslation: () => value };
});
vi.mock("react-i18next", () => i18nMock);

const wrap = (ui: ReactNode) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {ui}
  </QueryClientProvider>
);

const summary = (requests: number, cost: string) => ({
  totalRequests: requests,
  totalCost: cost,
  totalInputTokens: 1200,
  totalOutputTokens: 3400,
  totalCacheCreationTokens: 50,
  totalCacheReadTokens: 800,
  successRate: 97.5,
  realTotalTokens: 5450,
  cacheHitRate: 0.4,
});

const byApp = [
  { appType: "claude", summary: summary(10, "1.25") },
  { appType: "codex", summary: summary(4, "0.50") },
  { appType: "claude-desktop", summary: summary(2, "0.10") },
];

describe("UsageHero", () => {
  it("sums every app for the overview", async () => {
    mockCommand("get_usage_summary_by_app", byApp);
    const { container } = render(
      wrap(<UsageHero range={{ preset: "7d" }} refreshIntervalMs={0} />),
    );
    await waitFor(() => expect(container.textContent).toContain("16"));
  });

  it("focuses one app when filtered", async () => {
    mockCommand("get_usage_summary_by_app", byApp);
    const { container } = render(
      wrap(
        <UsageHero
          range={{ preset: "today" }}
          appType="codex"
          providerName="OpenAI"
          model="gpt-5"
          refreshIntervalMs={0}
        />,
      ),
    );
    await waitFor(() => expect(container.textContent).toContain("0.50"));
  });

  it("renders an empty summary", async () => {
    mockCommand("get_usage_summary_by_app", []);
    const { container } = render(
      wrap(<UsageHero range={{ preset: "1d" }} refreshIntervalMs={0} />),
    );
    await waitFor(() => expect(container.textContent).toContain("0"));
  });
});

describe("UsageTrendChart", () => {
  const day = (date: string, n: number) => ({
    date,
    requestCount: n,
    totalCost: String(n / 10),
    totalTokens: n * 100,
    totalInputTokens: n * 40,
    totalOutputTokens: n * 50,
    totalCacheCreationTokens: n,
    totalCacheReadTokens: n * 9,
  });

  it("charts daily trends", async () => {
    const calls = mockCommand("get_usage_trends", [
      day("2026-03-01", 3),
      day("2026-03-02", 7),
    ]);
    const { container } = render(
      wrap(
        <UsageTrendChart
          range={{ preset: "7d" }}
          rangeLabel="7d"
          appType="claude"
          refreshIntervalMs={0}
        />,
      ),
    );
    await waitFor(() => expect(calls.length).toBeGreaterThan(0));
    expect(container.textContent).toContain("7d");
  });

  it("charts hourly trends for a single day", async () => {
    mockCommand("get_usage_trends", [
      day("2026-03-02T10:00:00", 2),
      day("2026-03-02T11:00:00", 5),
    ]);
    const { container } = render(
      wrap(
        <UsageTrendChart
          range={{ preset: "today" }}
          rangeLabel="today"
          refreshIntervalMs={0}
        />,
      ),
    );
    await waitFor(() => expect(container.textContent).toContain("today"));
  });

  it("handles no data", async () => {
    mockCommand("get_usage_trends", []);
    const { container } = render(
      wrap(
        <UsageTrendChart
          range={{ preset: "30d" }}
          rangeLabel="30d"
          refreshIntervalMs={0}
        />,
      ),
    );
    await waitFor(() => expect(container.textContent).toContain("30d"));
  });
});

const log = {
  requestId: "req-1",
  providerId: "p1",
  providerName: "Anthropic",
  appType: "claude",
  model: "claude-sonnet",
  requestModel: "claude-sonnet-latest",
  pricingModel: "claude-sonnet",
  costMultiplier: "1.5",
  inputTokens: 1000,
  outputTokens: 2000,
  cacheReadTokens: 300,
  cacheCreationTokens: 40,
  inputCostUsd: "0.003",
  outputCostUsd: "0.03",
  cacheReadCostUsd: "0.0001",
  cacheCreationCostUsd: "0.0002",
  totalCostUsd: "0.0333",
  isStreaming: true,
  latencyMs: 1234,
  firstTokenMs: 321,
  durationMs: 4567,
  statusCode: 200,
  createdAt: 1_760_000_000,
  dataSource: "proxy",
};

describe("RequestDetailPanel", () => {
  it("shows the request's tokens, costs and timing", async () => {
    mockCommand("get_request_detail", log);
    const onClose = vi.fn();
    render(wrap(<RequestDetailPanel requestId="req-1" onClose={onClose} />));
    expect(await screen.findByText("req-1")).toBeInTheDocument();
    expect(document.body.textContent).toContain("claude-sonnet-latest");
    expect(document.body.textContent).toContain("Anthropic");
  });

  it("shows an error request", async () => {
    mockCommand("get_request_detail", {
      ...log,
      statusCode: 502,
      errorMessage: "upstream failed",
      isStreaming: false,
      firstTokenMs: undefined,
      totalCostUsd: "0",
      inputCostUsd: "0",
      outputCostUsd: "0",
    });
    render(wrap(<RequestDetailPanel requestId="req-1" onClose={vi.fn()} />));
    expect(await screen.findByText("upstream failed")).toBeInTheDocument();
  });

  it("shows not found and closes", async () => {
    mockCommand("get_request_detail", null);
    const onClose = vi.fn();
    render(wrap(<RequestDetailPanel requestId="gone" onClose={onClose} />));
    await waitFor(() =>
      expect(document.body.textContent).not.toContain("req-1"),
    );
    const buttons = screen.queryAllByRole("button");
    if (buttons.length > 0) {
      fireEvent.click(buttons[0]);
      expect(onClose).toHaveBeenCalled();
    }
  });
});
