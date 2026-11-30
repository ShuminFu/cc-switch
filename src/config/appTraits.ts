import type { AppId } from "@/lib/api/types";

/**
 * REF-10: frontend-only per-app traits of the provider list, card, dialogs
 * and mutations.
 *
 * `appCapabilities.ts` holds the facts the backend app registry also serves
 * (proxy takeover, additive mode, ...). The traits here only shape the UI,
 * so they live on the frontend alone. Components read a trait instead of
 * comparing `appId` against an app name; a lint rule forbids new
 * `appId === "…"` comparisons under `src/components/providers/**`.
 * The per-app slices of the provider form itself live in
 * `components/providers/forms/adapters/`.
 */
export interface AppTraits {
  /** The add dialog offers the universal-provider tab. */
  universalProviders: boolean;
  /** The empty state mentions the common-config snippet. */
  commonConfigSnippet: boolean;
  /**
   * How an official provider (no custom endpoint / key, direct login) is
   * recognised from its settings; also marks the apps whose official
   * provider can use the official-subscription usage template.
   */
  officialDetection?: "anthropicEnv" | "codexAuth" | "geminiEnv";
  /**
   * How the list marks the provider in use:
   * - `current`: the app's current provider (proxy-aware);
   * - `liveConfig`: no single current provider, providers present in the
   *   live config are highlighted instead (OpenCode);
   * - `defaultModel`: the provider owning the default model (OpenClaw);
   * - `modelProvider`: the live `model.provider` (Hermes).
   */
  activeProvider: "current" | "liveConfig" | "defaultModel" | "modelProvider";
  /** Where the ids of providers present in the live config come from (additive apps). */
  liveProviderIds?: "opencode" | "openclaw" | "hermes";
  /** OMO / OMO Slim providers live alongside the app's providers. */
  omoProviders: boolean;
  /** What "import current config" imports. */
  importSource:
    | "liveDefault"
    | "opencodeLive"
    | "openclawLive"
    | "hermesLive"
    | "claudeCode";
  /** The app is driven through the Claude Desktop bridge (status polling, proxy-mode badge). */
  claudeDesktopBridge: boolean;
  /** Which "needs routing" / "no routing support" badges the card shows. */
  routingBadges?: "claudeCode" | "codex";
  /** The official provider can be routed through the proxy takeover. */
  officialProxyTakeover: boolean;
  /** `settingsConfig.config` is a config.toml text whose fields the backend reads. */
  configToml: boolean;
  /** Providers marked read-only in the live config (managed by the app itself). */
  readOnlyEntries?: "hermesProvidersDict";
  /** Icon that older versions assigned automatically (dropped when it has no color). */
  legacyAutoIcon?: string;
  /** Coding-plan usage scripts are injected for known base URLs. */
  codingPlanUsage: boolean;
  /** Adding the official preset seeds the backend's official provider instead. */
  officialSeed?: "claudeDesktop" | "codex";
  /**
   * The `settingsConfig.env` variable holding the API key; without it the
   * Anthropic pair (`ANTHROPIC_AUTH_TOKEN`, then `ANTHROPIC_API_KEY`) is used.
   */
  envApiKey?: "GEMINI_API_KEY" | "CODEX_API_KEY";
}

const BASE: AppTraits = {
  universalProviders: false,
  commonConfigSnippet: false,
  activeProvider: "current",
  omoProviders: false,
  importSource: "liveDefault",
  claudeDesktopBridge: false,
  officialProxyTakeover: false,
  configToml: false,
  codingPlanUsage: false,
};

export const APP_TRAITS: Record<AppId, AppTraits> = {
  claude: {
    ...BASE,
    universalProviders: true,
    commonConfigSnippet: true,
    officialDetection: "anthropicEnv",
    routingBadges: "claudeCode",
    codingPlanUsage: true,
  },
  "claude-desktop": {
    ...BASE,
    importSource: "claudeCode",
    claudeDesktopBridge: true,
    officialSeed: "claudeDesktop",
  },
  codex: {
    ...BASE,
    universalProviders: true,
    commonConfigSnippet: true,
    officialDetection: "codexAuth",
    routingBadges: "codex",
    officialProxyTakeover: true,
    configToml: true,
    officialSeed: "codex",
    envApiKey: "CODEX_API_KEY",
  },
  gemini: {
    ...BASE,
    universalProviders: true,
    commonConfigSnippet: true,
    officialDetection: "geminiEnv",
    envApiKey: "GEMINI_API_KEY",
  },
  grokbuild: {
    ...BASE,
    legacyAutoIcon: "grok",
  },
  opencode: {
    ...BASE,
    activeProvider: "liveConfig",
    liveProviderIds: "opencode",
    omoProviders: true,
    importSource: "opencodeLive",
  },
  openclaw: {
    ...BASE,
    activeProvider: "defaultModel",
    liveProviderIds: "openclaw",
    importSource: "openclawLive",
  },
  hermes: {
    ...BASE,
    activeProvider: "modelProvider",
    liveProviderIds: "hermes",
    importSource: "hermesLive",
    readOnlyEntries: "hermesProvidersDict",
  },
};

/** Traits of `appId`; an unknown id gets the neutral defaults. */
export function getAppTraits(appId: AppId | string): AppTraits {
  return (APP_TRAITS as Record<string, AppTraits>)[appId] ?? BASE;
}
