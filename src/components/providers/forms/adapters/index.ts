import { claudeAdapter } from "./claude";
import { codexAdapter } from "./codex";
import { geminiAdapter } from "./gemini";
import { hermesAdapter } from "./hermes";
import { openclawAdapter } from "./openclaw";
import { opencodeAdapter } from "./opencode";
import type { FullFormAppId, ProviderFormAdapter } from "./types";

export type {
  ActivePreset,
  AnyProviderPreset,
  ApiKeyLinkInfo,
  AppFormState,
  AppStateContext,
  AppSubmit,
  FullFormAppId,
  PresetEntry,
  ProviderFormValues,
  ProviderFormAdapter,
  ProviderFormInitialData,
  SharedFieldState,
} from "./types";

/** Per-app adapter registry for the full ProviderForm (REF-19). */
export const providerFormAdapters: Record<FullFormAppId, ProviderFormAdapter> =
  {
    claude: claudeAdapter,
    codex: codexAdapter,
    gemini: geminiAdapter,
    opencode: opencodeAdapter,
    openclaw: openclawAdapter,
    hermes: hermesAdapter,
  };

export function isFullFormApp(appId: string): appId is FullFormAppId {
  return Object.prototype.hasOwnProperty.call(providerFormAdapters, appId);
}
