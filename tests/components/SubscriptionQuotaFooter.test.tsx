/** Subscription quota footer states (CCS-1406). */
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  SubscriptionQuotaView,
  countdownStr,
  utilizationColor,
} from "@/components/SubscriptionQuotaFooter";
import type { SubscriptionQuota } from "@/types/generated/ipc";

const quota = (over: Partial<SubscriptionQuota> = {}): SubscriptionQuota => ({
  tool: "claude",
  credentialStatus: "valid",
  credentialMessage: null,
  success: true,
  tiers: [
    { name: "five_hour", utilization: 42, resetsAt: null },
    { name: "seven_day", utilization: 95, resetsAt: null },
    { name: "unknown_tier", utilization: 10, resetsAt: null },
  ],
  extraUsage: null,
  error: null,
  queriedAt: Date.now(),
  ...over,
});

function view(q: SubscriptionQuota | undefined, inline = false) {
  const refetch = vi.fn();
  render(
    <SubscriptionQuotaView
      quota={q}
      loading={false}
      refetch={refetch}
      appIdForExpiredHint="claude"
      inline={inline}
    />,
  );
  return refetch;
}

describe("SubscriptionQuotaFooter", () => {
  it("renders nothing without credentials", () => {
    const { container } = render(
      <SubscriptionQuotaView
        quota={quota({ credentialStatus: "not_found" })}
        loading={false}
        refetch={vi.fn()}
        appIdForExpiredHint="claude"
      />,
    );
    expect(container.innerHTML).toBe("");
  });

  it("shows the known tiers with their utilization", () => {
    view(quota());
    expect(screen.getByText("subscription.title")).toBeInTheDocument();
    expect(screen.getByText("subscription.fiveHour")).toBeInTheDocument();
    expect(screen.getByText("subscription.sevenDay")).toBeInTheDocument();
    expect(screen.queryByText("unknown_tier")).toBeNull();
  });

  it("offers a refresh when the credentials expired", () => {
    const refetch = view(
      quota({ credentialStatus: "expired", success: false }),
    );
    expect(screen.getByText("subscription.expired")).toBeInTheDocument();
    fireEvent.click(screen.getByTitle("subscription.refresh"));
    expect(refetch).toHaveBeenCalled();
  });

  it("shows the query error inline and expanded", () => {
    view(quota({ success: false, error: "HTTP 500" }));
    expect(screen.getByText("HTTP 500")).toBeInTheDocument();
  });

  it("formats countdowns and colours", () => {
    expect(countdownStr(null)).toBeNull();
    expect(countdownStr(new Date(Date.now() - 1000).toISOString())).toBeNull();
    expect(
      countdownStr(new Date(Date.now() + 50 * 3600_000).toISOString()),
    ).toMatch(/^2d\d+h$/);
    expect(utilizationColor(95)).toContain("red");
    expect(utilizationColor(75)).toContain("orange");
    expect(utilizationColor(10)).toContain("green");
  });
});
