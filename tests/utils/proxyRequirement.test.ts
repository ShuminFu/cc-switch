import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api";
import type { Provider, ProviderMeta } from "@/types";
import {
  getProxyRequirement,
  type ProxyRequirementReason,
} from "@/utils/proxyRequirement";

const provider = (
  meta: ProviderMeta | undefined,
  overrides: Partial<Provider> = {},
): Pick<Provider, "category" | "meta" | "settingsConfig"> => ({
  category: "custom",
  meta,
  settingsConfig: {},
  ...overrides,
});

const codexToml = (wireApi: string) => `model_provider = "relay"
model = "gpt-5"

[model_providers.relay]
name = "relay"
base_url = "https://relay.example.com/v1"
wire_api = "${wireApi}"
`;

type Case = [
  string,
  AppId,
  Pick<Provider, "category" | "meta" | "settingsConfig">,
  ProxyRequirementReason | null,
];

const cases: Case[] = [
  // Claude
  [
    "claude copilot",
    "claude",
    provider({ providerType: "github_copilot" }),
    "copilot",
  ],
  [
    "claude copilot wins over openai_chat",
    "claude",
    provider({ providerType: "github_copilot", apiFormat: "openai_chat" }),
    "copilot",
  ],
  [
    "claude openai_chat",
    "claude",
    provider({ apiFormat: "openai_chat" }),
    "openaiChat",
  ],
  [
    "claude openai_responses",
    "claude",
    provider({ apiFormat: "openai_responses" }),
    "openaiResponses",
  ],
  [
    "claude gemini_native",
    "claude",
    provider({ apiFormat: "gemini_native" }),
    "geminiNative",
  ],
  ["claude anthropic", "claude", provider({ apiFormat: "anthropic" }), null],
  ["claude no meta", "claude", provider(undefined), null],
  [
    "claude format wins over full URL",
    "claude",
    provider({ apiFormat: "openai_chat", isFullUrl: true }),
    "openaiChat",
  ],
  ["claude full URL", "claude", provider({ isFullUrl: true }), "fullUrl"],
  [
    "claude official is never routed",
    "claude",
    provider(
      { providerType: "github_copilot", apiFormat: "openai_chat" },
      { category: "official" },
    ),
    null,
  ],
  // Copilot is a Claude-only concept
  [
    "codex copilot type is ignored",
    "codex",
    provider({ providerType: "github_copilot" }),
    null,
  ],

  // Codex / Grok Build
  [
    "codex meta openai_chat",
    "codex",
    provider({ apiFormat: "openai_chat" }),
    "openaiChat",
  ],
  [
    "codex meta anthropic",
    "codex",
    provider({ apiFormat: "anthropic" }),
    "anthropicMessages",
  ],
  [
    "codex wire_api chat from TOML",
    "codex",
    provider(undefined, { settingsConfig: { config: codexToml("chat") } }),
    "openaiChat",
  ],
  [
    "codex wire_api anthropic from TOML",
    "codex",
    provider(undefined, {
      settingsConfig: { config: codexToml("anthropic") },
    }),
    "anthropicMessages",
  ],
  [
    "codex wire_api responses from TOML",
    "codex",
    provider(undefined, {
      settingsConfig: { config: codexToml("responses") },
    }),
    null,
  ],
  [
    "codex chat wins over full URL",
    "codex",
    provider({ apiFormat: "openai_chat", isFullUrl: true }),
    "openaiChat",
  ],
  ["codex full URL", "codex", provider({ isFullUrl: true }), "fullUrl"],
  [
    "codex official is never routed",
    "codex",
    provider({ apiFormat: "openai_chat" }, { category: "official" }),
    null,
  ],
  [
    "grokbuild openai_chat",
    "grokbuild",
    provider({ apiFormat: "openai_chat" }),
    "openaiChat",
  ],
  [
    "grokbuild anthropic",
    "grokbuild",
    provider({ apiFormat: "anthropic" }),
    "anthropicMessages",
  ],
  [
    "grokbuild wire_api chat from TOML",
    "grokbuild",
    provider(undefined, { settingsConfig: { config: codexToml("chat") } }),
    "openaiChat",
  ],
  ["grokbuild full URL", "grokbuild", provider({ isFullUrl: true }), "fullUrl"],

  // Claude Desktop
  [
    "claude-desktop proxy mode",
    "claude-desktop",
    provider({ claudeDesktopMode: "proxy" }),
    "claudeDesktopProxy",
  ],
  [
    "claude-desktop direct mode",
    "claude-desktop",
    provider({ claudeDesktopMode: "direct" }),
    null,
  ],
  [
    "claude-desktop full URL is not a routing reason",
    "claude-desktop",
    provider({ isFullUrl: true }),
    null,
  ],
  [
    "claude-desktop official proxy mode",
    "claude-desktop",
    provider({ claudeDesktopMode: "proxy" }, { category: "official" }),
    null,
  ],

  // Apps without local routing
  [
    "gemini full URL",
    "gemini",
    provider({ isFullUrl: true, apiFormat: "openai_chat" }),
    null,
  ],
  [
    "opencode openai_chat",
    "opencode",
    provider({ apiFormat: "openai_chat" }),
    null,
  ],
  ["openclaw full URL", "openclaw", provider({ isFullUrl: true }), null],
  ["hermes full URL", "hermes", provider({ isFullUrl: true }), null],
];

describe("getProxyRequirement", () => {
  it.each(cases)("%s", (_name, appId, input, expected) => {
    expect(getProxyRequirement(appId, input)).toBe(expected);
  });

  it("ignores unknown persisted apiFormat values", () => {
    expect(
      getProxyRequirement(
        "claude",
        provider({ apiFormat: "some_future_format" as never }),
      ),
    ).toBeNull();
  });
});
