import { render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { ProviderCard } from "@/components/providers/ProviderCard";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/lib/query/failover", () => ({
  useProviderHealth: () => ({ data: undefined }),
}));

vi.mock("@/lib/query/queries", () => ({
  useUsageQuery: () => ({ data: undefined }),
}));

function renderCard(appId: AppId, provider: Provider) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderCard
        provider={provider}
        isCurrent={false}
        appId={appId}
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onConfigureUsage={vi.fn()}
        onOpenWebsite={vi.fn()}
        onDuplicate={vi.fn()}
        isProxyRunning={false}
      />
    </QueryClientProvider>,
  );
}

const make = (overrides: Partial<Provider>): Provider => ({
  id: "p1",
  name: "Relay",
  category: "custom",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://endpoint.example",
      ANTHROPIC_AUTH_TOKEN: "sk-x",
    },
  },
  ...overrides,
});

describe("ProviderCard displayed endpoint", () => {
  it("prefers notes, then website, then the configured endpoint", () => {
    const { unmount } = renderCard(
      "claude",
      make({ notes: "my notes", websiteUrl: "https://site.example" }),
    );
    expect(screen.getByText("my notes")).toBeInTheDocument();
    unmount();

    const second = renderCard(
      "claude",
      make({ websiteUrl: "https://site.example" }),
    );
    expect(screen.getByText("https://site.example")).toBeInTheDocument();
    second.unmount();

    renderCard("claude", make({}));
    expect(screen.getByText("https://endpoint.example")).toBeInTheDocument();
  });

  it("shows the Codex base_url when nothing else is set", () => {
    renderCard(
      "codex",
      make({
        settingsConfig: {
          auth: { OPENAI_API_KEY: "sk-x" },
          config: [
            'model_provider = "relay"',
            "",
            "[model_providers.relay]",
            'base_url = "https://codex.endpoint.example/v1"',
          ].join("\n"),
        },
      }),
    );
    expect(
      screen.getByText("https://codex.endpoint.example/v1"),
    ).toBeInTheDocument();
  });
});
