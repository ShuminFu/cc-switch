import { render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { ProviderCard } from "@/components/providers/ProviderCard";
import type { StreamCheckLogEntry } from "@/lib/api/connectivity-check";
import type { Provider } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/lib/query/failover", () => ({
  useProviderHealth: () => ({ data: undefined }),
}));

vi.mock("@/lib/query/queries", () => ({
  useUsageQuery: () => ({ data: undefined }),
}));

const TESTED_AT = 1_765_000_000; // Unix seconds

function renderCard(provider: Provider, lastCheck?: StreamCheckLogEntry) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderCard
        provider={provider}
        isCurrent={false}
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onConfigureUsage={vi.fn()}
        onOpenWebsite={vi.fn()}
        onDuplicate={vi.fn()}
        onTest={vi.fn()}
        isProxyRunning={false}
        lastCheck={lastCheck}
      />
    </QueryClientProvider>,
  );
}

const relay: Provider = {
  id: "relay",
  name: "Relay",
  category: "custom",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://relay.example",
      ANTHROPIC_AUTH_TOKEN: "sk-x",
    },
  },
};

const entry = (
  overrides: Partial<StreamCheckLogEntry>,
): StreamCheckLogEntry => ({
  providerId: "relay",
  status: "operational",
  success: true,
  message: "Reachable",
  responseTimeMs: 230,
  httpStatus: 200,
  testedAt: TESTED_AT,
  ...overrides,
});

const localTime = () => new Date(TESTED_AT * 1000).toLocaleString("zh");

describe("ProviderCard last connectivity check dot", () => {
  it("shows a green dot with latency and time for an operational result", () => {
    renderCard(relay, entry({}));
    const dot = screen.getByTestId("provider-last-check-dot");
    expect(dot).toHaveAttribute("data-status", "operational");
    expect(dot.className).toContain("bg-emerald-500");
    const label = `Reachable · 230 ms · ${localTime()}`;
    expect(dot).toHaveAttribute("aria-label", label);
    expect(dot).toHaveAttribute("title", label);
  });

  it("shows an amber dot for a degraded result", () => {
    renderCard(relay, entry({ status: "degraded", responseTimeMs: 7200 }));
    const dot = screen.getByTestId("provider-last-check-dot");
    expect(dot).toHaveAttribute("data-status", "degraded");
    expect(dot.className).toContain("bg-amber-500");
    expect(dot).toHaveAttribute(
      "aria-label",
      `Slow · 7200 ms · ${localTime()}`,
    );
  });

  it("shows a red dot with the stored message for a failed result", () => {
    renderCard(
      relay,
      entry({
        status: "failed",
        success: false,
        message: "Connection failed: dns error",
        responseTimeMs: null,
        httpStatus: null,
      }),
    );
    const dot = screen.getByTestId("provider-last-check-dot");
    expect(dot).toHaveAttribute("data-status", "failed");
    expect(dot.className).toContain("bg-red-500");
    expect(dot).toHaveAttribute(
      "aria-label",
      `Unreachable · Connection failed: dns error · ${localTime()}`,
    );
  });

  it("shows no dot when there is no stored result", () => {
    renderCard(relay, undefined);
    expect(
      screen.queryByTestId("provider-last-check-dot"),
    ).not.toBeInTheDocument();
  });

  it("never shows a dot for an official provider", () => {
    renderCard(
      { ...relay, id: "official", category: "official", settingsConfig: {} },
      entry({ providerId: "official" }),
    );
    expect(
      screen.queryByTestId("provider-last-check-dot"),
    ).not.toBeInTheDocument();
  });
});
