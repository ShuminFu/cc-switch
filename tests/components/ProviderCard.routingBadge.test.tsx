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

const ROUTING_LABEL = "需要路由";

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
  settingsConfig: {},
  ...overrides,
});

describe("ProviderCard routing badge", () => {
  it.each<[string, AppId, Provider]>([
    [
      "grokbuild chat",
      "grokbuild",
      make({ meta: { apiFormat: "openai_chat" } }),
    ],
    [
      "grokbuild anthropic",
      "grokbuild",
      make({ meta: { apiFormat: "anthropic" } }),
    ],
    [
      "claude copilot",
      "claude",
      make({
        meta: { providerType: "github_copilot" },
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://api.githubcopilot.com" },
        },
      }),
    ],
    [
      "claude full URL",
      "claude",
      make({
        meta: { isFullUrl: true },
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://relay.example.com/v1/messages" },
        },
      }),
    ],
    [
      "claude gemini_native",
      "claude",
      make({
        meta: { apiFormat: "gemini_native" },
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://relay.example.com" },
        },
      }),
    ],
    [
      "codex full URL",
      "codex",
      make({
        meta: { isFullUrl: true },
        settingsConfig: { auth: { OPENAI_API_KEY: "sk" }, config: "" },
      }),
    ],
    [
      "claude-desktop proxy mode",
      "claude-desktop",
      make({ meta: { claudeDesktopMode: "proxy" } }),
    ],
  ])("shows the badge for %s", (_name, appId, provider) => {
    renderCard(appId, provider);
    expect(screen.getByText(ROUTING_LABEL)).toBeInTheDocument();
  });

  it.each<[string, AppId, Provider]>([
    [
      "official claude with openai_chat",
      "claude",
      make({ category: "official", meta: { apiFormat: "openai_chat" } }),
    ],
    [
      "official codex full URL",
      "codex",
      make({ category: "official", meta: { isFullUrl: true } }),
    ],
    [
      "claude anthropic",
      "claude",
      make({
        meta: { apiFormat: "anthropic" },
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://relay.example.com" },
        },
      }),
    ],
  ])("hides the badge for %s", (_name, appId, provider) => {
    renderCard(appId, provider);
    expect(screen.queryByText(ROUTING_LABEL)).not.toBeInTheDocument();
  });
});
