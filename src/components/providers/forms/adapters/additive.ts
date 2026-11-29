import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import type { ProviderCategory } from "@/types";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import {
  OPENCLAW_DEFAULT_CONFIG,
  OPENCODE_DEFAULT_CONFIG,
} from "../helpers/opencodeFormUtils";
import { HERMES_DEFAULT_CONFIG } from "../hooks/useHermesFormState";
import { providerKeyError, type ProviderKeyState } from "./providerKey";
import type { AppFormAdapter } from "./types";

/**
 * Additive apps (OpenCode / OpenClaw / Hermes): every provider is stored
 * under its own provider key in the live config.
 */

export interface OpenCodeFormState extends ProviderKeyState {
  modelCount: number;
}

export interface OmoDraft {
  omoAgents: Record<string, Record<string, unknown>>;
  omoCategories: Record<string, Record<string, unknown>>;
  omoOtherFieldsStr: string;
}

export const opencodeFormAdapter = {
  appId: "opencode" as const,
  defaultConfig: OPENCODE_DEFAULT_CONFIG,
  presetEntries: () =>
    opencodeProviderPresets.map((preset, index) => ({
      id: `opencode-${index}`,
      preset,
    })),
  /** Hard error (i18n key) that blocks saving, or null. */
  blockingIssue: (state: ProviderKeyState) =>
    providerKeyError(state, "opencode."),
  validate: (state: OpenCodeFormState) =>
    state.modelCount === 0 ? ["opencode.modelsRequired"] : [],
  /**
   * OMO / OMO Slim providers store agents / categories / other fields
   * instead of a provider config (other fields were validated before);
   * regular OpenCode providers keep the editor JSON (`fallback`).
   */
  toSettingsConfig: (
    {
      category,
      omoDraft: draft,
    }: { category: ProviderCategory | undefined; omoDraft: OmoDraft },
    fallback: string,
  ): string => {
    if (category !== "omo" && category !== "omo-slim") return fallback;
    const omoConfig: Record<string, unknown> = {};
    if (Object.keys(draft.omoAgents).length > 0) {
      omoConfig.agents = draft.omoAgents;
    }
    if (category === "omo" && Object.keys(draft.omoCategories).length > 0) {
      omoConfig.categories = draft.omoCategories;
    }
    if (draft.omoOtherFieldsStr.trim()) {
      const otherFields = parseOmoOtherFieldsObject(draft.omoOtherFieldsStr);
      if (otherFields) {
        omoConfig.otherFields = otherFields;
      }
    }
    return JSON.stringify(omoConfig);
  },
} satisfies AppFormAdapter;

export const openclawFormAdapter = {
  appId: "openclaw" as const,
  defaultConfig: OPENCLAW_DEFAULT_CONFIG,
  presetEntries: () =>
    openclawProviderPresets.map((preset, index) => ({
      id: `openclaw-${index}`,
      preset,
    })),
  blockingIssue: (state: ProviderKeyState) =>
    providerKeyError(state, "openclaw."),
  validate: () => [],
} satisfies AppFormAdapter;

export const hermesFormAdapter = {
  appId: "hermes" as const,
  defaultConfig: HERMES_DEFAULT_CONFIG,
  presetEntries: () =>
    hermesProviderPresets.map((preset, index) => ({
      id: `hermes-${index}`,
      preset,
    })),
  blockingIssue: (state: ProviderKeyState) =>
    providerKeyError(state, "hermes.form."),
  validate: () => [],
} satisfies AppFormAdapter;
