import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import {
  CLAUDE_DEFAULT_CONFIG,
  CODEX_DEFAULT_CONFIG,
  GEMINI_DEFAULT_CONFIG,
  OPENCLAW_DEFAULT_CONFIG,
  OPENCODE_DEFAULT_CONFIG,
} from "../helpers/opencodeFormUtils";
import { HERMES_DEFAULT_CONFIG } from "../hooks/useHermesFormState";
import type { ProviderFormMeta } from "./formSchema";
import type {
  AnyProviderPreset,
  ProviderFormInitialData,
  PresetEntry,
  ProviderFormAdapterHook,
  ProviderFormAppId,
} from "./types";
import {
  initialClaudeFormMeta,
  useClaudeFormAdapter,
} from "./useClaudeFormAdapter";
import {
  initialCodexFormMeta,
  useCodexFormAdapter,
} from "./useCodexFormAdapter";
import { useGeminiFormAdapter } from "./useGeminiFormAdapter";
import { useHermesFormAdapter } from "./useHermesFormAdapter";
import { useOpenClawFormAdapter } from "./useOpenClawFormAdapter";
import { useOpenCodeFormAdapter } from "./useOpenCodeFormAdapter";

export interface ProviderFormAdapterRegistration {
  /** The app's adapter hook; ProviderFormShell mounts exactly one. */
  useAdapter: ProviderFormAdapterHook;
  /** Preset selector entries (`<app>-<index>` ids, see useProviderCategory). */
  presetEntries: PresetEntry[];
  /** settingsConfig of a new provider before any preset is applied. */
  defaultSettingsConfig: string;
  /** REF-11: the adapter's `formMeta` sections, from the stored meta. */
  initialFormMeta?: (
    initialData: ProviderFormInitialData | undefined,
  ) => Partial<ProviderFormMeta>;
}

const toPresetEntries = (
  prefix: string,
  presets: readonly AnyProviderPreset[],
): PresetEntry[] =>
  presets.map((preset, index) => ({ id: `${prefix}-${index}`, preset }));

/** REF-10: the per-app slices of ProviderForm. */
export const PROVIDER_FORM_ADAPTERS: Record<
  ProviderFormAppId,
  ProviderFormAdapterRegistration
> = {
  claude: {
    useAdapter: useClaudeFormAdapter as ProviderFormAdapterHook,
    presetEntries: toPresetEntries(
      "claude",
      providerPresets.filter((p) => !p.hidden),
    ),
    defaultSettingsConfig: CLAUDE_DEFAULT_CONFIG,
    initialFormMeta: initialClaudeFormMeta,
  },
  codex: {
    useAdapter: useCodexFormAdapter as ProviderFormAdapterHook,
    presetEntries: toPresetEntries("codex", codexProviderPresets),
    defaultSettingsConfig: CODEX_DEFAULT_CONFIG,
    initialFormMeta: initialCodexFormMeta,
  },
  gemini: {
    useAdapter: useGeminiFormAdapter as ProviderFormAdapterHook,
    presetEntries: toPresetEntries("gemini", geminiProviderPresets),
    defaultSettingsConfig: GEMINI_DEFAULT_CONFIG,
  },
  opencode: {
    useAdapter: useOpenCodeFormAdapter as ProviderFormAdapterHook,
    presetEntries: toPresetEntries("opencode", opencodeProviderPresets),
    defaultSettingsConfig: OPENCODE_DEFAULT_CONFIG,
  },
  openclaw: {
    useAdapter: useOpenClawFormAdapter as ProviderFormAdapterHook,
    presetEntries: toPresetEntries("openclaw", openclawProviderPresets),
    defaultSettingsConfig: OPENCLAW_DEFAULT_CONFIG,
  },
  hermes: {
    useAdapter: useHermesFormAdapter as ProviderFormAdapterHook,
    presetEntries: toPresetEntries("hermes", hermesProviderPresets),
    defaultSettingsConfig: HERMES_DEFAULT_CONFIG,
  },
};
