import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import type { Provider } from "@/types";
import { ProviderCard } from "@/components/providers/ProviderCard";
import { createTestQueryClient } from "../utils/testQueryClient";

const { useUsageQueryMock } = vi.hoisted(() => ({
  useUsageQueryMock: vi.fn(),
}));

vi.mock("@/lib/query/queries", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/query/queries")>()),
  useUsageQuery: (...args: unknown[]) => useUsageQueryMock(...args),
}));

// Footers own their own queries and are tested elsewhere; here we only care
// which one the card picks.
vi.mock("@/components/providers/ProviderShareDialog", () => ({
  ProviderShareDialog: ({
    provider,
    onOpenChange,
  }: {
    provider: { name: string };
    onOpenChange: (open: boolean) => void;
  }) => (
    <div role="dialog" aria-label={`share ${provider.name}`}>
      <button type="button" onClick={() => onOpenChange(false)}>
        close share
      </button>
    </div>
  ),
}));

vi.mock("@/components/UsageFooter", () => ({
  default: ({ inline }: { inline: boolean }) => (
    <div>{inline ? "usage-footer-inline" : "usage-footer-expanded"}</div>
  ),
}));
vi.mock("@/components/SubscriptionQuotaFooter", () => ({
  default: () => <div>subscription-footer</div>,
}));
vi.mock("@/components/CopilotQuotaFooter", () => ({
  default: () => <div>copilot-footer</div>,
}));
vi.mock("@/components/CodexOauthQuotaFooter", () => ({
  default: () => <div>codex-oauth-footer</div>,
}));

type Props = ComponentProps<typeof ProviderCard>;

const thirdParty: Provider = {
  id: "p1",
  name: "Relay One",
  category: "third_party",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://relay.example.com",
      ANTHROPIC_AUTH_TOKEN: "sk-x",
    },
  },
};

function renderCard(overrides: Partial<Props> = {}) {
  const props: Props = {
    provider: thirdParty,
    isCurrent: false,
    appId: "claude",
    onSwitch: vi.fn(),
    onEdit: vi.fn(),
    onDelete: vi.fn(),
    onConfigureUsage: vi.fn(),
    onOpenWebsite: vi.fn(),
    onDuplicate: vi.fn(),
    isProxyRunning: false,
    ...overrides,
  };
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderCard {...props} />
    </QueryClientProvider>,
  );
  return props;
}

const btn = (name: string | RegExp) => screen.getByRole("button", { name });

describe("ProviderCard (QA-09)", () => {
  beforeEach(() => {
    useUsageQueryMock.mockReset().mockReturnValue({ data: undefined });
  });

  it("wires each action to the provider it belongs to", () => {
    const onTest = vi.fn();
    const onOpenTerminal = vi.fn();
    const props = renderCard({ onTest, onOpenTerminal });

    expect(
      screen.getByRole("heading", { name: "Relay One" }),
    ).toBeInTheDocument();
    expect(btn("provider.dragHandle")).toBeInTheDocument();

    fireEvent.click(btn("provider.enable"));
    fireEvent.click(btn("common.edit"));
    fireEvent.click(btn("provider.duplicate"));
    fireEvent.click(btn("provider.connectivityCheck"));
    fireEvent.click(btn("provider.configureUsage"));
    fireEvent.click(btn("provider.openTerminal"));
    fireEvent.click(btn("common.delete"));

    expect(props.onSwitch).toHaveBeenCalledWith(thirdParty);
    expect(props.onEdit).toHaveBeenCalledWith(thirdParty);
    expect(props.onDuplicate).toHaveBeenCalledWith(thirdParty);
    expect(onTest).toHaveBeenCalledWith(thirdParty);
    expect(props.onConfigureUsage).toHaveBeenCalledWith(thirdParty);
    expect(onOpenTerminal).toHaveBeenCalledWith(thirdParty);
    expect(props.onDelete).toHaveBeenCalledWith(thirdParty);
    expect(screen.getByText("usage-footer-inline")).toBeInTheDocument();
  });

  it("opens the endpoint URL from the base URL", () => {
    const props = renderCard();
    fireEvent.click(btn("https://relay.example.com"));
    expect(props.onOpenWebsite).toHaveBeenCalledWith(
      "https://relay.example.com",
    );
  });

  it("prefers the website URL over the base URL", () => {
    const props = renderCard({
      provider: { ...thirdParty, websiteUrl: "https://relay.example.com/home" },
    });
    fireEvent.click(btn("https://relay.example.com/home"));
    expect(props.onOpenWebsite).toHaveBeenCalledWith(
      "https://relay.example.com/home",
    );
  });

  it("shows notes instead of a URL and does not open them", () => {
    const props = renderCard({
      provider: { ...thirdParty, notes: "  team account  " },
    });
    const notes = btn("team account");
    expect(notes).toBeDisabled();
    fireEvent.click(notes);
    expect(props.onOpenWebsite).not.toHaveBeenCalled();
  });

  it("shows 'not configured' when no URL can be derived", () => {
    renderCard({
      appId: "grokbuild",
      provider: { id: "g", name: "Grok", settingsConfig: {} },
    });
    expect(btn("provider.notConfigured")).toBeDisabled();
  });

  it("hides the connectivity check for an official provider but keeps subscription usage config", () => {
    const onTest = vi.fn();
    const official: Provider = {
      id: "claude-official",
      name: "Claude Official",
      category: "official",
      settingsConfig: { env: {} },
    };
    const props = renderCard({ provider: official, onTest });

    expect(screen.getByText("claudeCode.noRoutingSupport")).toBeInTheDocument();
    fireEvent.click(btn("provider.connectivityCheck"));
    fireEvent.click(btn("provider.configureUsage"));
    expect(onTest).not.toHaveBeenCalled();
    // Claude supports official subscription quota, so usage config stays.
    expect(props.onConfigureUsage).toHaveBeenCalledWith(official);
    // Official without subscription usage shows no footer at all.
    expect(screen.queryByText(/footer/)).not.toBeInTheDocument();
  });

  it("hides usage config for an official provider of an app without subscription quota", () => {
    const props = renderCard({
      appId: "grokbuild",
      provider: {
        id: "grok-official",
        name: "Grok",
        category: "official",
        settingsConfig: {},
      },
    });
    fireEvent.click(btn("provider.configureUsage"));
    expect(props.onConfigureUsage).not.toHaveBeenCalled();
  });

  it("shows the subscription quota for an official provider with subscription usage", () => {
    renderCard({
      provider: {
        id: "claude-official",
        name: "Claude Official",
        category: "official",
        settingsConfig: { env: {} },
        meta: {
          usage_script: {
            enabled: true,
            language: "javascript",
            code: "",
            templateType: "official_subscription",
          },
        },
      },
    });
    expect(screen.getByText("subscription-footer")).toBeInTheDocument();
  });

  it("blocks switching to an official provider while the proxy owns the config", () => {
    const props = renderCard({
      isProxyTakeover: true,
      isProxyRunning: true,
      provider: {
        id: "claude-official",
        name: "Claude Official",
        category: "official",
        settingsConfig: { env: {} },
      },
    });
    const enable = btn("provider.enable");
    expect(enable).toBeDisabled();
    fireEvent.click(enable);
    expect(props.onSwitch).not.toHaveBeenCalled();
  });

  it("marks non-Anthropic formats as needing the routing proxy", () => {
    renderCard({
      provider: { ...thirdParty, meta: { apiFormat: "openai_chat" } },
    });
    expect(screen.getByText("claudeCode.needsRouting")).toBeInTheDocument();
  });

  it("shows the partner star", () => {
    renderCard({ provider: { ...thirdParty, meta: { isPartner: true } } });
    expect(screen.getByTitle("provider.officialPartner")).toBeInTheDocument();
  });

  it("shows queue priority and breaker health in failover mode", () => {
    const onToggleFailover = vi.fn();
    renderCard({
      isProxyRunning: true,
      isAutoFailoverEnabled: true,
      isInFailoverQueue: true,
      failoverPriority: 2,
      onToggleFailover,
      health: {
        provider_id: "p1",
        app_type: "claude",
        is_healthy: false,
        consecutive_failures: 5,
        last_success_at: null,
        last_failure_at: null,
        last_error: "boom",
        updated_at: "now",
      },
    });
    expect(screen.getByText("P2")).toBeInTheDocument();
    expect(screen.getByTitle("health.consecutiveFailures")).toBeInTheDocument();
    fireEvent.click(btn("failover.inQueue"));
    expect(onToggleFailover).toHaveBeenCalledWith(false);
  });

  it("uses dedicated quota footers for Copilot and Codex OAuth and hides usage config", () => {
    const props = renderCard({
      provider: {
        ...thirdParty,
        meta: { providerType: "github_copilot" },
      },
    });
    expect(screen.getByText("copilot-footer")).toBeInTheDocument();
    fireEvent.click(btn("provider.configureUsage"));
    expect(props.onConfigureUsage).not.toHaveBeenCalled();
  });

  it("uses the Codex OAuth quota footer", () => {
    renderCard({
      appId: "codex",
      provider: {
        id: "cx",
        name: "Codex OAuth",
        settingsConfig: { auth: {}, config: "" },
        meta: { providerType: "codex_oauth" },
      },
    });
    expect(screen.getByText("codex-oauth-footer")).toBeInTheDocument();
  });

  it("collapses and expands multi-plan usage", async () => {
    useUsageQueryMock.mockReturnValue({
      data: { success: true, data: [{ planName: "a" }, { planName: "b" }] },
    });
    renderCard({
      provider: {
        ...thirdParty,
        meta: {
          usage_script: { enabled: true, language: "javascript", code: "x" },
        },
      },
    });
    expect(screen.getByText("usage.multiplePlans")).toBeInTheDocument();
    // Multiple plans auto-expand the detail footer.
    expect(
      await screen.findByText("usage-footer-expanded"),
    ).toBeInTheDocument();
    fireEvent.click(btn("usage.collapse"));
    expect(screen.queryByText("usage-footer-expanded")).not.toBeInTheDocument();
    fireEvent.click(btn("usage.expand"));
    expect(screen.getByText("usage-footer-expanded")).toBeInTheDocument();
  });

  it("does not query an untrusted deep-link usage script", () => {
    renderCard({
      isCurrent: true,
      provider: {
        ...thirdParty,
        meta: {
          usage_script: {
            enabled: true,
            language: "javascript",
            code: "x",
            untrusted: true,
          },
        },
      },
    });
    expect(useUsageQueryMock).toHaveBeenCalledWith(
      "p1",
      "claude",
      expect.objectContaining({ enabled: false, autoQueryInterval: 0 }),
    );
  });

  it("labels Codex providers that need chat-to-responses routing", async () => {
    renderCard({
      appId: "codex",
      provider: {
        id: "cx2",
        name: "Codex Relay",
        settingsConfig: {
          auth: { OPENAI_API_KEY: "sk" },
          config:
            'model_provider = "r"\nbase_url = "https://cx.example.com/v1"\nwire_api = "chat"\n',
        },
      },
    });
    expect(await screen.findByText("codex.needsRouting")).toBeInTheDocument();
    await waitFor(() => expect(btn("https://cx.example.com/v1")).toBeEnabled());
  });

  it("labels the Codex official provider by takeover state", () => {
    renderCard({
      appId: "codex",
      isProxyTakeover: true,
      provider: {
        id: "codex-official",
        name: "OpenAI",
        category: "official",
        settingsConfig: { auth: {}, config: "" },
      },
    });
    expect(screen.getByText("codex.officialRouting")).toBeInTheDocument();
    // Routable official provider is not blocked under takeover.
    expect(btn("provider.enable")).toBeEnabled();
  });

  it("marks Claude Desktop proxy-mode providers", () => {
    renderCard({
      appId: "claude-desktop",
      provider: { ...thirdParty, meta: { claudeDesktopMode: "proxy" } },
    });
    expect(screen.getByText("claudeDesktop.modeProxy")).toBeInTheDocument();
  });

  it("shows OMO badges and toggles the OMO provider", () => {
    const onDisableOmo = vi.fn();
    renderCard({
      appId: "opencode",
      isOmo: true,
      isCurrent: true,
      onDisableOmo,
    });
    expect(screen.getByText("OMO")).toBeInTheDocument();
    fireEvent.click(btn("provider.inUse"));
    expect(onDisableOmo).toHaveBeenCalledTimes(1);
  });

  it("routes the OMO Slim disable to its own handler", () => {
    const onDisableOmo = vi.fn();
    const onDisableOmoSlim = vi.fn();
    renderCard({
      appId: "opencode",
      isOmoSlim: true,
      isCurrent: true,
      onDisableOmo,
      onDisableOmoSlim,
    });
    expect(screen.getByText("Slim")).toBeInTheDocument();
    fireEvent.click(btn("provider.inUse"));
    expect(onDisableOmoSlim).toHaveBeenCalledTimes(1);
    expect(onDisableOmo).not.toHaveBeenCalled();
  });

  it("removes an OpenCode provider from the live config", () => {
    const onRemoveFromConfig = vi.fn();
    renderCard({
      appId: "opencode",
      isInConfig: true,
      onRemoveFromConfig,
    });
    fireEvent.click(btn("provider.removeFromConfig"));
    expect(onRemoveFromConfig).toHaveBeenCalledWith(thirdParty);
  });

  it("makes Hermes dict entries read-only", () => {
    const props = renderCard({
      appId: "hermes",
      provider: {
        ...thirdParty,
        settingsConfig: { _cc_source: "providers_dict" },
      },
    });
    expect(screen.getByText("provider.managedByHermes")).toBeInTheDocument();
    const [edit, del] = screen.getAllByRole("button", {
      name: "provider.managedByHermesHint",
    });
    expect(edit).toBeDisabled();
    fireEvent.click(del);
    expect(props.onDelete).not.toHaveBeenCalled();
  });

  it("opens and closes the share dialog for this provider (FEAT-13)", () => {
    renderCard();
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(btn(/分享|share/i));
    expect(
      screen.getByRole("dialog", { name: "share Relay One" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "close share" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
