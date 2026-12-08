import type { ReactNode } from "react";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SessionUsageSummary } from "@/components/sessions/SessionUsageSummary";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { SessionUsageSummary as SessionUsageSummaryData } from "@/types/usage";

const apiMocks = vi.hoisted(() => ({
  getSessionUsage: vi.fn(),
}));

vi.mock("@/lib/api/usage", () => ({
  usageApi: {
    getSessionUsage: (...args: unknown[]) => apiMocks.getSessionUsage(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && "requests" in options
        ? `${key}:${options.requests}|${options.tokens}|${options.cost}|${options.count}`
        : key,
    i18n: { language: "en", resolvedLanguage: "en" },
  }),
}));

const SUMMARY: SessionUsageSummaryData = {
  totalRequests: 2,
  totalCost: "0.350000",
  totalInputTokens: 400,
  totalOutputTokens: 100,
  totalCacheCreationTokens: 5,
  totalCacheReadTokens: 20,
  realTotalTokens: 1525,
  firstRequestAt: 10_000,
  lastRequestAt: 12_000,
};

function renderSummary(providerId: string, sessionId = "S") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>
      <TooltipProvider>{children}</TooltipProvider>
    </QueryClientProvider>
  );
  return render(
    <SessionUsageSummary providerId={providerId} sessionId={sessionId} />,
    { wrapper },
  );
}

describe("SessionUsageSummary", () => {
  beforeEach(() => {
    apiMocks.getSessionUsage.mockReset();
  });

  it("renders requests, tokens and cost from the API result", async () => {
    apiMocks.getSessionUsage.mockResolvedValue(SUMMARY);

    renderSummary("claude", "S");

    const summary = await screen.findByTestId("session-usage-summary");
    expect(summary).toHaveTextContent(
      "sessionManager.usage.summary:2|1.5K|$0.3500|2",
    );
    expect(apiMocks.getSessionUsage).toHaveBeenCalledWith("claude", "S");
  });

  it("queries Codex sessions too", async () => {
    apiMocks.getSessionUsage.mockResolvedValue({
      ...SUMMARY,
      totalRequests: 1,
    });

    renderSummary("codex", "T");

    expect(
      await screen.findByTestId("session-usage-summary"),
    ).toHaveTextContent("sessionManager.usage.summary:1|1.5K|$0.3500|1");
    expect(apiMocks.getSessionUsage).toHaveBeenCalledWith("codex", "T");
  });

  it("is reachable with Tab and shows the 30-day hint on focus", async () => {
    apiMocks.getSessionUsage.mockResolvedValue(SUMMARY);
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>
        <TooltipProvider delayDuration={0}>{children}</TooltipProvider>
      </QueryClientProvider>
    );
    // Mirrors the session detail header: copy-path buttons sit before it.
    render(
      <>
        <button type="button">sourcePath</button>
        <SessionUsageSummary providerId="claude" sessionId="S" />
        <button type="button">after</button>
      </>,
      { wrapper },
    );

    const trigger = await screen.findByTestId("session-usage-summary");
    const user = userEvent.setup();
    await user.tab();
    expect(document.activeElement).toHaveTextContent("sourcePath");
    await user.tab();
    expect(document.activeElement).toBe(trigger);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "sessionManager.usage.hint",
    );
    expect(trigger).toHaveAttribute("type", "button");
  });

  it("renders nothing when the session has no usage", async () => {
    apiMocks.getSessionUsage.mockResolvedValue(null);

    const { container } = renderSummary("claude");

    await waitFor(() =>
      expect(apiMocks.getSessionUsage).toHaveBeenCalledTimes(1),
    );
    expect(container).toBeEmptyDOMElement();
    expect(screen.queryByTestId("session-usage-summary")).toBeNull();
  });

  it("renders nothing and skips the backend for unsupported providers", async () => {
    apiMocks.getSessionUsage.mockResolvedValue(SUMMARY);

    for (const providerId of ["gemini", "opencode"]) {
      const { container, unmount } = renderSummary(providerId);
      // Give a (wrongly) enabled query a chance to resolve.
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(container).toBeEmptyDOMElement();
      unmount();
    }
    expect(apiMocks.getSessionUsage).not.toHaveBeenCalled();
  });

  it("renders nothing on error", async () => {
    apiMocks.getSessionUsage.mockRejectedValue(new Error("db locked"));

    const { container } = renderSummary("claude");

    await waitFor(() =>
      expect(apiMocks.getSessionUsage).toHaveBeenCalledTimes(1),
    );
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(container).toBeEmptyDOMElement();
  });
});
