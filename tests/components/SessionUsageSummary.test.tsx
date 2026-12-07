import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import i18n from "i18next";
import { http, HttpResponse } from "msw";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { SessionUsageSummary } from "@/components/sessions/SessionUsageSummary";
import { TooltipProvider } from "@/components/ui/tooltip";
import en from "@/i18n/locales/en.json";
import type { SessionUsageSummary as SessionUsage } from "@/types/usage";
import { server } from "../msw/server";

const TAURI_ENDPOINT = "http://tauri.local";

const SUMMARY: SessionUsage = {
  requestCount: 12,
  inputTokens: 1_200_000,
  outputTokens: 34_000,
  cacheReadTokens: 800_000,
  cacheCreationTokens: 100_000,
  totalCostUsd: "1.84",
  models: ["claude-sonnet-4-5", "claude-haiku-4-5"],
  firstAt: 1_760_000_000,
  lastAt: 1_760_003_600,
  hasUnpriced: false,
};

function serveUsage(usage: SessionUsage | null) {
  const requests: unknown[] = [];
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_session_usage`, async ({ request }) => {
      requests.push(await request.json());
      return HttpResponse.json(usage);
    }),
  );
  return requests;
}

function renderSummary(providerId: string, sessionId = "session-1") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <TooltipProvider delayDuration={0}>
        <SessionUsageSummary providerId={providerId} sessionId={sessionId} />
      </TooltipProvider>
    </QueryClientProvider>,
  );
}

describe("SessionUsageSummary", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage("zh");
  });

  it("shows requests, tokens and cost of the session", async () => {
    const requests = serveUsage(SUMMARY);
    renderSummary("codex", "thread-1");

    expect(
      await screen.findByText(
        "12 req · 1.20M in / 34.0K out · cache 900.0K · $1.84",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText(/includes unpriced requests/)).toBeNull();
    expect(requests).toEqual([{ appType: "codex", sessionId: "thread-1" }]);

    await userEvent.hover(screen.getByTestId("session-usage-summary"));
    expect(
      (
        await screen.findAllByText(
          "Models: claude-sonnet-4-5, claude-haiku-4-5",
        )
      ).length,
    ).toBeGreaterThan(0);
  });

  it("notes requests that are still unpriced", async () => {
    serveUsage({ ...SUMMARY, totalCostUsd: "0.0042", hasUnpriced: true });
    renderSummary("claude");

    expect(
      await screen.findByText(
        "12 req · 1.20M in / 34.0K out · cache 900.0K · $0.0042",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText("· includes unpriced requests"),
    ).toBeInTheDocument();
  });

  it("renders nothing when the session has no recorded usage", async () => {
    const requests = serveUsage(null);
    const { container } = renderSummary("gemini");

    await waitFor(() => expect(requests).toHaveLength(1));
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });

  it("does not query providers whose usage has no session ids", async () => {
    const requests = serveUsage(SUMMARY);
    const { container } = renderSummary("opencode");

    // Give a request the chance to go out before asserting that none did.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(requests).toHaveLength(0);
    expect(container).toBeEmptyDOMElement();
  });
});
