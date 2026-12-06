import type { AppId } from "@/lib/api";
import type { ClaudeApiFormat, Provider } from "@/types";
import {
  extractCodexWireApi,
  isCodexAnthropicWireApi,
  isCodexChatWireApi,
} from "@/utils/providerConfigUtils";

/**
 * Why a provider only works through the local routing service (proxy).
 *
 * This is the single source of truth for both the "needs routing" badge on
 * provider cards and the warning shown when switching to such a provider
 * while the proxy is stopped, so the two can never disagree.
 */
export type ProxyRequirementReason =
  | "copilot"
  | "openaiChat"
  | "openaiResponses"
  | "geminiNative"
  | "anthropicMessages"
  | "claudeDesktopProxy"
  | "fullUrl";

type ProxyRequirementProvider = Pick<
  Provider,
  "category" | "meta" | "settingsConfig"
>;

/**
 * Claude Code API formats other than native Anthropic Messages need the
 * proxy for format conversion. Exhaustive on purpose: a new ClaudeApiFormat
 * fails type-checking here until it is classified.
 */
function claudeApiFormatReason(
  format: ClaudeApiFormat,
): ProxyRequirementReason | null {
  switch (format) {
    case "anthropic":
      return null;
    case "openai_chat":
      return "openaiChat";
    case "openai_responses":
      return "openaiResponses";
    case "gemini_native":
      return "geminiNative";
    default: {
      const unhandled: never = format;
      void unhandled;
      // Unknown values persisted by a newer/older build: no routing claim.
      return null;
    }
  }
}

function codexWireApi(provider: ProxyRequirementProvider): string | undefined {
  const config = (provider.settingsConfig as Record<string, unknown> | null)
    ?.config;
  return typeof config === "string" ? extractCodexWireApi(config) : undefined;
}

/**
 * Returns why `provider` needs the local routing service for `appId`, or
 * null when it can be used directly. Official providers never need it.
 *
 * Precedence (first match wins): Copilot → Claude API format
 * (openai_chat / openai_responses / gemini_native) → Codex/Grok Build chat
 * format → Codex/Grok Build Anthropic format → Claude Desktop proxy mode →
 * full-URL mode (Claude / Codex / Grok Build).
 */
export function getProxyRequirement(
  appId: AppId,
  provider: ProxyRequirementProvider,
): ProxyRequirementReason | null {
  if (provider.category === "official") return null;

  const meta = provider.meta;

  if (appId === "claude") {
    if (meta?.providerType === "github_copilot") return "copilot";
    const formatReason = meta?.apiFormat
      ? claudeApiFormatReason(meta.apiFormat)
      : null;
    if (formatReason) return formatReason;
  }

  if (appId === "codex" || appId === "grokbuild") {
    const wireApi = codexWireApi(provider);
    if (meta?.apiFormat === "openai_chat" || isCodexChatWireApi(wireApi)) {
      return "openaiChat";
    }
    if (meta?.apiFormat === "anthropic" || isCodexAnthropicWireApi(wireApi)) {
      return "anthropicMessages";
    }
  }

  if (appId === "claude-desktop" && meta?.claudeDesktopMode === "proxy") {
    return "claudeDesktopProxy";
  }

  if (
    meta?.isFullUrl &&
    (appId === "claude" || appId === "codex" || appId === "grokbuild")
  ) {
    return "fullUrl";
  }

  return null;
}
