import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SubscriptionQuotaView } from "@/components/SubscriptionQuotaFooter";
import type { SubscriptionQuota } from "@/types/subscription";

const failed = (error: string | null): SubscriptionQuota => ({
  tool: "claude",
  credentialStatus: "valid",
  credentialMessage: null,
  success: false,
  tiers: [],
  extraUsage: null,
  error,
  queriedAt: null,
});

describe("SubscriptionQuotaView inline failure (CCS-174 follow-up)", () => {
  it("shows the backend error text inline", () => {
    render(
      <SubscriptionQuotaView
        quota={failed("GitHub token expired")}
        loading={false}
        refetch={vi.fn()}
        appIdForExpiredHint="claude"
        inline
      />,
    );
    expect(screen.getByText("GitHub token expired")).toBeInTheDocument();
  });

  it("falls back to the generic message without an error", () => {
    render(
      <SubscriptionQuotaView
        quota={failed(null)}
        loading={false}
        refetch={vi.fn()}
        appIdForExpiredHint="claude"
        inline
      />,
    );
    expect(screen.getByText("subscription.queryFailed")).toBeInTheDocument();
  });
});
