import type { TFunction } from "i18next";
import {
  opencodeProviderPresets,
  type OpenCodeProviderPreset,
} from "@/config/opencodeProviderPresets";
import {
  openclawProviderPresets,
  rebaseOpenClawSuggestedDefaults,
  type OpenClawProviderPreset,
  type OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import {
  hermesProviderPresets,
  type HermesProviderPreset,
} from "@/config/hermesProviderPresets";
import type { ProviderCategory } from "@/types";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import {
  OPENCLAW_DEFAULT_CONFIG,
  OPENCODE_DEFAULT_CONFIG,
} from "../helpers/opencodeFormUtils";
import { HERMES_DEFAULT_CONFIG } from "../hooks/useHermesFormState";
import { providerKeyError, type ProviderKeyState } from "./providerKey";
import {
  hermesPresetFormValues,
  openclawPresetFormValues,
  opencodePresetFormValues,
} from "./presetValues";
import type { AppFormAdapter, AppSubmitValues } from "./types";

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

/** Everything the OpenCode section hands over on submit. */
export interface OpenCodeSubmitState extends OpenCodeFormState {
  category: ProviderCategory | undefined;
  isEditMode: boolean;
  omoDraft: OmoDraft;
}

const isOmoCategory = (category: ProviderCategory | undefined) =>
  category === "omo" || category === "omo-slim";

/**
 * Hard check of the OMO "other fields" JSON: a syntax error or a
 * non-object would corrupt the saved config.
 */
function omoOtherFieldsIssue(draft: OmoDraft, t: TFunction): string | null {
  if (!draft.omoOtherFieldsStr.trim()) return null;
  try {
    if (parseOmoOtherFieldsObject(draft.omoOtherFieldsStr)) return null;
    return t("omo.jsonMustBeObject", {
      field: t("omo.otherFields", { defaultValue: "Other Config" }),
      defaultValue: "{{field}} must be a JSON object",
    });
  } catch {
    return t("omo.invalidJson", {
      defaultValue: "Other Fields contains invalid JSON",
    });
  }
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
  presetFormValues: opencodePresetFormValues,
  /**
   * What a preset (or `null`: custom) resets: the OMO draft for OMO
   * presets, else the provider config (`undefined`: the empty config).
   */
  presetState: (preset: OpenCodeProviderPreset | null) =>
    preset && isOmoCategory(preset.category)
      ? { omo: true as const }
      : { omo: false as const, config: preset?.settingsConfig },
  /**
   * OMO providers: other-fields JSON check, the OMO settingsConfig and a
   * generated key for new providers. Regular providers: the provider-key
   * check, the model prompt and the key itself.
   */
  collectSubmitValues: (
    state: OpenCodeSubmitState,
    t: TFunction,
    fallback: string,
  ): AppSubmitValues => {
    if (isOmoCategory(state.category)) {
      const prefix = state.category === "omo" ? "omo" : "omo-slim";
      return {
        blockingIssue: omoOtherFieldsIssue(state.omoDraft, t),
        settingsConfig: opencodeFormAdapter.toSettingsConfig(state, fallback),
        providerKey: state.isEditMode
          ? undefined
          : `${prefix}-${crypto.randomUUID().slice(0, 8)}`,
        presetCategory: state.category,
      };
    }
    const keyError = opencodeFormAdapter.blockingIssue(state);
    return {
      blockingIssue: keyError ? t(keyError) : null,
      issues: opencodeFormAdapter.validate(state).map((key) => t(key)),
      providerKey: state.providerKey,
    };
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
  presetFormValues: openclawPresetFormValues,
  /** Provider config and suggested default models of a preset. */
  presetState: (preset: OpenClawProviderPreset | null) => ({
    config: preset?.settingsConfig,
    suggestedDefaults: preset?.suggestedDefaults,
  }),
  /**
   * The provider-key check and key, and the preset's suggested default
   * models re-keyed to the submitted provider key.
   */
  collectSubmitValues: (
    state: ProviderKeyState & {
      suggestedDefaults: OpenClawSuggestedDefaults | undefined;
    },
    t: TFunction,
  ): AppSubmitValues => {
    const keyError = openclawFormAdapter.blockingIssue(state);
    return {
      blockingIssue: keyError ? t(keyError) : null,
      providerKey: state.providerKey,
      suggestedDefaults:
        state.suggestedDefaults && state.providerKey
          ? rebaseOpenClawSuggestedDefaults(
              state.suggestedDefaults,
              state.providerKey,
            )
          : state.suggestedDefaults,
    };
  },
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
  presetFormValues: hermesPresetFormValues,
  /** Provider config of a preset (`undefined`: the empty config). */
  presetState: (preset: HermesProviderPreset | null) => ({
    config: preset?.settingsConfig,
  }),
  /** The provider-key check and the key itself. */
  collectSubmitValues: (
    state: ProviderKeyState,
    t: TFunction,
  ): AppSubmitValues => {
    const keyError = hermesFormAdapter.blockingIssue(state);
    return {
      blockingIssue: keyError ? t(keyError) : null,
      providerKey: state.providerKey,
    };
  },
} satisfies AppFormAdapter;
