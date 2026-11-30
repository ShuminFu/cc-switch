import type { TFunction } from "i18next";
import { buildLocalProxyRequestOverrides } from "@/lib/requestOverrides";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type { AppSubmitValues } from "./types";

/**
 * App-specific provider meta keys. ProviderForm clears them on every save
 * (so switching apps or options never leaves stale values behind); the
 * active app's section sets the ones it owns (CCS-213).
 */
export const APP_META_DEFAULTS: Partial<ProviderMeta> = {
  commonConfigEnabled: undefined,
  claudeDesktopMode: undefined,
  authBinding: undefined,
  githubAccountId: undefined,
  codexChatReasoning: undefined,
  promptCacheRouting: undefined,
  customUserAgent: undefined,
  localProxyRequestOverrides: undefined,
  promptCaching: undefined,
  apiFormat: undefined,
  apiKeyField: undefined,
  impersonateClaudeCode: undefined,
  maxOutputTokens: undefined,
  isFullUrl: undefined,
};

/**
 * Combine the contributions of several parts of one app section: the first
 * blocking issue wins, issues are concatenated, everything else is merged
 * (later parts win).
 */
export function mergeSubmitValues(
  ...parts: AppSubmitValues[]
): AppSubmitValues {
  const merged: AppSubmitValues = {};
  for (const part of parts) {
    const { blockingIssue, issues, meta, ...rest } = part;
    if (blockingIssue && !merged.blockingIssue) {
      merged.blockingIssue = blockingIssue;
    }
    if (issues?.length) merged.issues = [...(merged.issues ?? []), ...issues];
    if (meta) merged.meta = { ...merged.meta, ...meta };
    Object.assign(merged, rest);
  }
  return merged;
}

/** Local-proxy request options shared by Claude and Codex providers. */
export interface RequestOptionsState {
  category: ProviderCategory | undefined;
  customUserAgent: string;
  /** JSON object text of extra request headers. */
  headersOverride: string;
  /** JSON object text of request body overrides. */
  bodyOverride: string;
  isFullUrl: boolean;
}

/**
 * Custom user agent, request overrides and full-URL mode of a non-official
 * Claude / Codex provider. Invalid override JSON blocks saving.
 */
export function requestOptionsSubmitValues(
  state: RequestOptionsState,
  t: TFunction,
): AppSubmitValues {
  const custom = state.category !== "official";
  const overrides = custom
    ? buildLocalProxyRequestOverrides(state.headersOverride, state.bodyOverride)
    : {};
  if (overrides.error) {
    return {
      blockingIssue: t("providerForm.localProxyRequestOverridesInvalid", {
        error: overrides.error,
      }),
    };
  }
  return {
    meta: {
      customUserAgent: custom
        ? state.customUserAgent.trim() || undefined
        : undefined,
      localProxyRequestOverrides: custom ? overrides.overrides : undefined,
      isFullUrl: custom && state.isFullUrl ? true : undefined,
    },
  };
}

/** Category of providers that get the "missing endpoint / key" prompts. */
export function wantsEndpointAndKey(
  category: ProviderCategory | undefined,
): boolean {
  // cloud_provider（如 Bedrock）通过模板变量处理认证，跳过通用校验
  return category !== "official" && category !== "cloud_provider";
}
