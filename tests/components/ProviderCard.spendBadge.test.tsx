import { render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderCard } from "@/components/providers/ProviderCard";
import type { Provider } from "@/types";
import type { ProviderLimitStatus } from "@/types/usage";
import { createTestQueryClient } from "../utils/testQueryClient";
import { server } from "../msw/server";

vi.mock("@/lib/query/failover", () => ({
  useProviderHealth: () => ({ data: undefined }),
}));

vi.mock("@/lib/query/queries", () => ({
  useUsageQuery: () => ({ data: undefined }),
}));

let limitCalls: Array<Record<string, unknown>> = [];
let limitStatus: ProviderLimitStatus;

function renderCard(provider: Provider, isProxyRunning = false) {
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
        isProxyRunning={isProxyRunning}
      />
    </QueryClientProvider>,
  );
}

const relay = (meta?: Provider["meta"]): Provider => ({
  id: "relay",
  name: "Relay",
  category: "custom",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://relay.example",
      ANTHROPIC_AUTH_TOKEN: "sk-x",
    },
  },
  meta,
});

describe("ProviderCard spend badge", () => {
  beforeEach(() => {
    limitCalls = [];
    limitStatus = {
      providerId: "relay",
      dailyUsage: "1.200000",
      dailyLimit: "5.00",
      dailyExceeded: false,
      monthlyUsage: "10.000000",
      monthlyLimit: "100.00",
      monthlyExceeded: false,
    };
    server.use(
      http.post(
        "http://tauri.local/check_provider_limits",
        async ({ request }) => {
          limitCalls.push((await request.json()) as Record<string, unknown>);
          return HttpResponse.json(limitStatus);
        },
      ),
    );
  });

  it("shows spend against the limit with the highest ratio", async () => {
    renderCard(relay({ limitDailyUsd: "5", limitMonthlyUsd: "100" }));

    const badge = await screen.findByTestId("provider-spend-badge");
    expect(badge).toHaveTextContent("$1.20 / $5 today");
    expect(badge).toHaveAttribute("data-level", "ok");
    const title = badge.getAttribute("title") ?? "";
    expect(title).toContain("Today: $1.20 / $5");
    expect(title).toContain("This month: $10.00 / $100");
    expect(title).toContain("local proxy on this device");
    expect(limitCalls).toEqual([{ providerId: "relay", appType: "claude" }]);
  });

  it("turns amber at 80 % of the limit", async () => {
    limitStatus = { ...limitStatus, dailyUsage: "4.100000" };
    renderCard(relay({ limitDailyUsd: "5" }));

    const badge = await screen.findByTestId("provider-spend-badge");
    expect(badge).toHaveAttribute("data-level", "warn");
    expect(badge.className).toContain("bg-amber-100");
    expect(badge.getAttribute("title")).toContain(
      "This month: $10.00 (no limit)",
    );
  });

  it("turns red when today's proxied cost reaches the daily limit", async () => {
    limitStatus = {
      ...limitStatus,
      dailyUsage: "5.000000",
      dailyExceeded: true,
    };
    renderCard(relay({ limitDailyUsd: "5" }));

    const badge = await screen.findByTestId("provider-spend-badge");
    expect(badge).toHaveAttribute("data-level", "exceeded");
    expect(badge.className).toContain("bg-red-100");
    expect(badge).toHaveTextContent("$5.00 / $5 today");
  });

  it("shows the monthly period when it is closer to its limit", async () => {
    limitStatus = { ...limitStatus, monthlyUsage: "90.000000" };
    renderCard(relay({ limitDailyUsd: "5", limitMonthlyUsd: "100" }));

    const badge = await screen.findByTestId("provider-spend-badge");
    expect(badge).toHaveTextContent("$90.00 / $100 this month");
    expect(badge).toHaveAttribute("data-level", "warn");
  });

  it("makes no check_provider_limits call for providers without limits", async () => {
    renderCard(relay(undefined), true);
    renderCard(relay({ costMultiplier: "1.5" }), true);

    // Give any (unexpected) query a chance to fire.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(limitCalls).toHaveLength(0);
    expect(
      screen.queryByTestId("provider-spend-badge"),
    ).not.toBeInTheDocument();
  });

  it("re-checks when the limit is edited so the colour does not lag behind", async () => {
    limitStatus = {
      ...limitStatus,
      dailyUsage: "6.000000",
      dailyLimit: "5.00",
      dailyExceeded: true,
    };
    const client = createTestQueryClient();
    const cardFor = (meta: Provider["meta"]) => (
      <QueryClientProvider client={client}>
        <ProviderCard
          provider={relay(meta)}
          isCurrent={false}
          appId="claude"
          onSwitch={vi.fn()}
          onEdit={vi.fn()}
          onDelete={vi.fn()}
          onConfigureUsage={vi.fn()}
          onOpenWebsite={vi.fn()}
          onDuplicate={vi.fn()}
          isProxyRunning={false}
        />
      </QueryClientProvider>
    );
    const { rerender } = render(cardFor({ limitDailyUsd: "5" }));

    const badge = await screen.findByTestId("provider-spend-badge");
    expect(badge).toHaveAttribute("data-level", "exceeded");
    expect(limitCalls).toHaveLength(1);

    // The user raises the limit; the backend now reports it as not exceeded.
    limitStatus = {
      ...limitStatus,
      dailyLimit: "10.00",
      dailyExceeded: false,
    };
    rerender(cardFor({ limitDailyUsd: "10" }));

    await waitFor(() => expect(limitCalls).toHaveLength(2));
    await waitFor(() =>
      expect(screen.getByTestId("provider-spend-badge")).toHaveAttribute(
        "data-level",
        "ok",
      ),
    );
    expect(screen.getByTestId("provider-spend-badge")).toHaveTextContent(
      "$6.00 / $10 today",
    );
  });

  it("refreshes every 60 s while the proxy runs", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      renderCard(relay({ limitDailyUsd: "5" }), true);
      await waitFor(() => expect(limitCalls).toHaveLength(1));
      await vi.advanceTimersByTimeAsync(60_000);
      await waitFor(() => expect(limitCalls).toHaveLength(2));
    } finally {
      vi.useRealTimers();
    }
  });
});
