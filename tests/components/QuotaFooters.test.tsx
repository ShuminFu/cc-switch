import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import UsageFooter from "@/components/UsageFooter";
import CopilotQuotaFooter from "@/components/CopilotQuotaFooter";
import SubscriptionQuotaFooter, {
  SubscriptionQuotaView,
  countdownStr,
  utilizationColor,
} from "@/components/SubscriptionQuotaFooter";
import type { Provider } from "@/types";
import type { SubscriptionQuota } from "@/types/subscription";
import { createTestQueryClient } from "../utils/testQueryClient";
import { mockCommand } from "../utils/mockCommand";

const i18nMock = vi.hoisted(() => {
  const value = {
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "count" in opts ? `${key}:${opts.count}` : key,
    i18n: { language: "en" },
  };
  return { useTranslation: () => value };
});
vi.mock("react-i18next", () => i18nMock);

const wrap = (ui: ReactNode) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {ui}
  </QueryClientProvider>
);

const provider = (meta: Provider["meta"] = {}): Provider => ({
  id: "p1",
  name: "P1",
  settingsConfig: {},
  meta,
});

function renderUsage(
  props: Partial<Parameters<typeof UsageFooter>[0]> = {},
  meta?: Provider["meta"],
) {
  return render(
    wrap(
      <UsageFooter
        provider={provider(meta)}
        providerId="p1"
        appId="claude"
        usageEnabled
        isCurrent
        {...props}
      />,
    ),
  );
}

describe("UsageFooter", () => {
  it("renders nothing when usage queries are disabled", () => {
    const { container } = renderUsage({ usageEnabled: false });
    expect(container).toBeEmptyDOMElement();
  });

  it("shows a single plan with used / remaining / extra", async () => {
    mockCommand("queryProviderUsage", {
      success: true,
      data: [
        {
          planName: "Pro",
          used: 10,
          total: 100,
          remaining: 5,
          unit: "USD",
          extra: "renews soon",
        },
      ],
    });
    renderUsage();
    expect(await screen.findByText("renews soon")).toBeInTheDocument();
    expect(screen.getByText("5.00")).toBeInTheDocument();
    expect(screen.getByText("usage.remaining")).toBeInTheDocument();
  });

  it("shows several plans and an expired plan", async () => {
    mockCommand("queryProviderUsage", {
      success: true,
      data: [
        { planName: "A", used: 1, total: 10, remaining: 9, unit: "$" },
        {
          planName: "B",
          isValid: false,
          invalidMessage: "expired!",
          remaining: 0,
        },
      ],
    });
    renderUsage();
    expect(await screen.findByText("usage.planUsage")).toBeInTheDocument();
    expect(screen.getByText(/A/)).toBeInTheDocument();
  });

  it("renders inline plans", async () => {
    mockCommand("queryProviderUsage", {
      success: true,
      data: [{ planName: "Inline", used: 3, remaining: 7, unit: "$" }],
    });
    renderUsage({ inline: true });
    expect(await screen.findByText("7.00")).toBeInTheDocument();
  });

  it("renders token plans as quota tiers", async () => {
    mockCommand("queryProviderUsage", {
      success: true,
      data: [
        {
          planName: "five_hour",
          used: 42,
          extra: JSON.stringify({
            resetsAt: new Date(Date.now() + 3_600_000).toISOString(),
            usedValueUsd: 4.2,
            maxValueUsd: 10,
          }),
        },
        { planName: "weekly", used: 95, extra: "2030-01-01T00:00:00Z" },
      ],
    });
    renderUsage({ inline: true }, {
      usage_script: {
        enabled: true,
        language: "javascript",
        code: "",
        templateType: "token_plan",
      },
    } as Provider["meta"]);
    await waitFor(() =>
      expect(document.body.textContent).toContain("subscription."),
    );
  });

  it("shows the failure and refetches on demand", async () => {
    const calls = mockCommand("queryProviderUsage", {
      success: false,
      error: "bad key",
    });
    renderUsage();
    expect(await screen.findByText("bad key")).toBeInTheDocument();
    fireEvent.click(screen.getByTitle("usage.refreshUsage"));
    await waitFor(() => expect(calls.length).toBeGreaterThan(1));
  });

  it("shows an inline failure when the query rejects", async () => {
    mockCommand("queryProviderUsage", new Error("network down"));
    renderUsage({ inline: true });
    // useUsageQuery retries once after 1.5 s before failing.
    expect(
      await screen.findByText("usage.queryFailed", {}, { timeout: 4000 }),
    ).toBeInTheDocument();
  });
});

const quota = (over: Partial<SubscriptionQuota> = {}): SubscriptionQuota => ({
  tool: "claude",
  credentialStatus: "valid",
  credentialMessage: null,
  success: true,
  tiers: [
    {
      name: "five_hour",
      utilization: 30,
      resetsAt: new Date(Date.now() + 2 * 3_600_000).toISOString(),
    },
    {
      name: "seven_day",
      utilization: 92,
      resetsAt: new Date(Date.now() + 3 * 86_400_000).toISOString(),
    },
  ],
  extraUsage: {
    isEnabled: true,
    monthlyLimit: 50,
    usedCredits: 12.5,
    utilization: 25,
    currency: "USD",
  },
  error: null,
  queriedAt: Date.now() - 120_000,
  ...over,
});

describe("SubscriptionQuotaView", () => {
  const view = (q: SubscriptionQuota | undefined, inline = false) => {
    const refetch = vi.fn();
    const utils = render(
      <SubscriptionQuotaView
        quota={q}
        loading={false}
        refetch={refetch}
        appIdForExpiredHint="claude"
        inline={inline}
      />,
    );
    return { refetch, ...utils };
  };

  it("hides without credentials", () => {
    expect(view(undefined).container).toBeEmptyDOMElement();
    expect(
      view(quota({ credentialStatus: "not_found" })).container,
    ).toBeEmptyDOMElement();
    expect(
      view(quota({ credentialStatus: "parse_error" })).container,
    ).toBeEmptyDOMElement();
  });

  it("shows tiers and refreshes", () => {
    const { refetch, container } = view(quota());
    expect(container.textContent).toContain("30");
    expect(container.textContent).toContain("92");
    fireEvent.click(screen.getAllByRole("button")[0]);
    expect(refetch).toHaveBeenCalled();
  });

  it("shows tiers inline", () => {
    const { container } = view(quota(), true);
    expect(container.textContent).toContain("subscription.fiveHour");
  });

  it("shows expired credentials, inline and block", () => {
    const expired = quota({ credentialStatus: "expired", success: false });
    expect(view(expired).container.textContent).not.toBe("");
    expect(view(expired, true).container.textContent).not.toBe("");
  });

  it("shows query errors, inline and block", () => {
    const failed = quota({ success: false, error: "rate limited", tiers: [] });
    expect(view(failed).container.textContent).toContain("rate limited");
    expect(view(failed, true).container.textContent).not.toBe("");
  });

  it("helpers color and count down", () => {
    expect(utilizationColor(95)).not.toBe(utilizationColor(10));
    expect(countdownStr(null)).toBeNull();
    expect(
      countdownStr(new Date(Date.now() - 1000).toISOString()),
    ).toBeDefined();
    expect(
      countdownStr(new Date(Date.now() + 90 * 60_000).toISOString()),
    ).toMatch(/\d/);
    expect(
      countdownStr(new Date(Date.now() + 3 * 86_400_000).toISOString()),
    ).toMatch(/\d/);
  });
});

describe("SubscriptionQuotaFooter", () => {
  it("renders nothing for a non-current provider", () => {
    const { container } = render(
      wrap(<SubscriptionQuotaFooter appId="claude" isCurrent={false} />),
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("queries the quota of the current provider", async () => {
    const calls = mockCommand("get_subscription_quota", quota());
    const { container } = render(
      wrap(<SubscriptionQuotaFooter appId="claude" isCurrent />),
    );
    await waitFor(() => expect(container.textContent).toContain("92"));
    expect(calls.length).toBeGreaterThan(0);
  });
});

describe("CopilotQuotaFooter", () => {
  const detail = (entitlement: number, remaining: number) => ({
    entitlement,
    remaining,
    percent_remaining: entitlement ? (remaining / entitlement) * 100 : 100,
    unlimited: entitlement === 0,
  });
  const usage = {
    copilot_plan: "individual",
    quota_reset_date: new Date(Date.now() + 5 * 86_400_000).toISOString(),
    quota_snapshots: {
      chat: detail(0, 0),
      completions: detail(0, 0),
      premium_interactions: detail(300, 60),
    },
  };

  it("shows premium usage of the default account", async () => {
    const calls = mockCommand("copilot_get_usage", usage);
    const { container } = render(wrap(<CopilotQuotaFooter isCurrent />));
    await waitFor(() => expect(container.textContent).toContain("80"));
    fireEvent.click(screen.getAllByRole("button")[0]);
    await waitFor(() => expect(calls.length).toBeGreaterThan(1));
  });

  it("queries the bound account, inline", async () => {
    const calls = mockCommand("copilot_get_usage_for_account", usage);
    const { container } = render(
      wrap(
        <CopilotQuotaFooter
          inline
          meta={{
            authBinding: {
              source: "managed_account",
              authProvider: "github_copilot",
              accountId: "acc-1",
            },
          }}
        />,
      ),
    );
    await waitFor(() => expect(container.textContent).toContain("individual"));
    expect(calls[0]).toEqual({ accountId: "acc-1" });
  });

  it("renders nothing until a quota arrives", () => {
    mockCommand("copilot_get_usage", new Error("not logged in"));
    const { container } = render(wrap(<CopilotQuotaFooter />));
    expect(container).toBeEmptyDOMElement();
  });
});
