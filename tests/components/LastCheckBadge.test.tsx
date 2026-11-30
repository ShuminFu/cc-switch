import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  LastCheckBadge,
  lastReachabilityKey,
} from "@/components/providers/LastCheckBadge";

describe("LastCheckBadge (UX-25)", () => {
  it("renders nothing before a check, then latency and age after", () => {
    const qc = new QueryClient();
    const { rerender } = render(
      <QueryClientProvider client={qc}>
        <LastCheckBadge appId="claude" providerId="p1" />
      </QueryClientProvider>,
    );
    expect(screen.queryByTestId("last-check-badge")).toBeNull();

    qc.setQueryData(lastReachabilityKey("claude", "p1"), {
      status: "operational",
      success: true,
      message: "ok",
      responseTimeMs: 412,
      testedAt: Math.floor(Date.now() / 1000) - 60,
      retryCount: 0,
    });
    rerender(
      <QueryClientProvider client={qc}>
        <LastCheckBadge appId="claude" providerId="p1" />
      </QueryClientProvider>,
    );
    const badge = screen.getByTestId("last-check-badge");
    expect(badge.textContent).toContain("✓");
    expect(badge.textContent).toContain("412 ms");
    expect(badge.textContent).toMatch(/minute|min|分钟/);
  });
});
