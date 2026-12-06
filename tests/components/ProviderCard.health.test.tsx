import { render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderCard } from "@/components/providers/ProviderCard";
import type { Provider } from "@/types";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";

vi.mock("@/lib/query/queries", () => ({
  useUsageQuery: () => ({ data: undefined }),
}));

let healthCalls = 0;

const provider: Provider = {
  id: "relay",
  name: "Relay",
  category: "custom",
  settingsConfig: {
    env: { ANTHROPIC_BASE_URL: "https://relay.example.com" },
  },
};

function renderCard(props: {
  isProxyRunning: boolean;
  isInFailoverQueue: boolean;
}) {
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
        isProxyRunning={props.isProxyRunning}
        isInFailoverQueue={props.isInFailoverQueue}
      />
    </QueryClientProvider>,
  );
}

const flush = async () => {
  for (let i = 0; i < 5; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
};

describe("ProviderCard health polling", () => {
  beforeEach(() => {
    healthCalls = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_provider_health`, () => {
        healthCalls += 1;
        return HttpResponse.json({
          provider_id: provider.id,
          app_type: "claude",
          is_healthy: true,
          consecutive_failures: 0,
          last_success_at: null,
          last_failure_at: null,
          last_error: null,
          updated_at: "2026-01-01T00:00:00Z",
        });
      }),
    );
  });

  it.each([
    { isProxyRunning: false, isInFailoverQueue: false },
    { isProxyRunning: false, isInFailoverQueue: true },
    { isProxyRunning: true, isInFailoverQueue: false },
  ])("does not request health when %o", async (props) => {
    renderCard(props);
    await flush();
    expect(healthCalls).toBe(0);
    expect(screen.queryByText("正常")).not.toBeInTheDocument();
  });

  it("renders the health badge when the proxy runs and the card is queued", async () => {
    renderCard({ isProxyRunning: true, isInFailoverQueue: true });

    await waitFor(() => expect(screen.getByText("正常")).toBeInTheDocument());
    expect(healthCalls).toBeGreaterThan(0);
  });
});
