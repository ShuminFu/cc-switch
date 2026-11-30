import type { AppId } from "@/lib/api";
import { claudeFormAdapter } from "./claude";
import { claudeDesktopFormAdapter } from "./claudeDesktop";
import { codexFormAdapter } from "./codex";
import { geminiFormAdapter } from "./gemini";
import { grokBuildFormAdapter } from "./grokbuild";
import {
  hermesFormAdapter,
  openclawFormAdapter,
  opencodeFormAdapter,
} from "./additive";
import type { AppFormAdapter } from "./types";

export type { AppFormAdapter } from "./types";
export {
  claudeFormAdapter,
  type ClaudeFormState,
  type ClaudeMetaState,
} from "./claude";
export {
  codexFormAdapter,
  normalizeCodexCatalogModelsForSave,
  normalizeCodexChatReasoningForSave,
  type CodexFormState,
  type CodexMetaState,
} from "./codex";
export {
  geminiFormAdapter,
  parseEnvString,
  type GeminiFormState,
} from "./gemini";
export {
  claudeDesktopFormAdapter,
  type ClaudeDesktopPresetState,
  type ClaudeDesktopSubmitState,
} from "./claudeDesktop";
export {
  grokApiBackendFromApiFormat,
  grokBuildFormAdapter,
  type GrokBuildFormState,
  type GrokBuildPresetState,
  type GrokBuildSubmitState,
} from "./grokbuild";
export {
  hermesFormAdapter,
  openclawFormAdapter,
  opencodeFormAdapter,
  type OmoDraft,
  type OpenCodeFormState,
} from "./additive";
export {
  PROVIDER_KEY_PATTERN,
  providerKeyError,
  type ProviderKeyState,
} from "./providerKey";

/**
 * Registry of per-app form adapters (CCS-213). Lookups stay precisely typed
 * (`formAdapters.codex` is the Codex adapter with its own state types).
 */
export const formAdapters = {
  claude: claudeFormAdapter,
  "claude-desktop": claudeDesktopFormAdapter,
  codex: codexFormAdapter,
  gemini: geminiFormAdapter,
  grokbuild: grokBuildFormAdapter,
  opencode: opencodeFormAdapter,
  openclaw: openclawFormAdapter,
  hermes: hermesFormAdapter,
} satisfies Partial<Record<AppId, AppFormAdapter>>;

/** Apps whose providers are keyed by a user-chosen provider key. */
export type AdditiveAppId = "opencode" | "openclaw" | "hermes";

/** settingsConfig JSON for a new provider of `appId` (Claude's as fallback). */
export function defaultSettingsConfigFor(appId: AppId): string {
  const registry: Partial<Record<AppId, AppFormAdapter>> = formAdapters;
  return registry[appId]?.defaultConfig ?? claudeFormAdapter.defaultConfig;
}
