/**
 * Hermes Agent provider presets configuration
 * Hermes uses custom_providers array in config.yaml
 */
import type { ProviderCategory } from "../types";
import { jsonField } from "../types/providerSettings";
import type { PresetTheme, TemplateValueConfig } from "./claudeProviderPresets";
import { presetList } from "./vendors/projections";

/**
 * Marker field and source values that `hermes_config.rs::get_providers`
 * injects onto each settings payload. Kept in sync with the Rust constants
 * `PROVIDER_SOURCE_FIELD` / `PROVIDER_SOURCE_CUSTOM_LIST` / `PROVIDER_SOURCE_DICT`.
 */
export const HERMES_PROVIDER_SOURCE_FIELD = "_cc_source";
export const HERMES_PROVIDER_SOURCE_CUSTOM_LIST = "custom_providers";
export const HERMES_PROVIDER_SOURCE_DICT = "providers_dict";

/**
 * True when the provider was sourced from Hermes' v12+ `providers:` dict —
 * CC Switch renders those read-only and routes edits to Hermes Web UI.
 */
export function isHermesReadOnlyProvider(settingsConfig: unknown): boolean {
  return (
    jsonField(settingsConfig, HERMES_PROVIDER_SOURCE_FIELD) ===
    HERMES_PROVIDER_SOURCE_DICT
  );
}

/**
 * A model entry under a Hermes custom_provider.
 *
 * Serialized to YAML as a dict keyed by `id`:
 *
 * ```yaml
 * models:
 *   anthropic/claude-opus-4-8:
 *     context_length: 200000
 * ```
 *
 * Hermes' `_VALID_CUSTOM_PROVIDER_FIELDS` (hermes_cli/config.py) does not include
 * `max_tokens` at the per-model level — writing it produces an "unknown field"
 * warning on Hermes startup. Max tokens is a per-request parameter, not a
 * provider-level config.
 *
 * 由 Rust 生成（REF-24）。
 */
export type HermesModel =
  import("@/lib/api/bindings/provider_settings").HermesModel;

/**
 * Top-level `model:` defaults suggested by a preset.
 *
 * Written to the YAML `model:` section when the user switches to this provider.
 * Per-model `context_length` lives on the individual `HermesModel` entries and
 * flows through `custom_providers[].models`, not this object.
 */
export interface HermesSuggestedDefaults {
  model: {
    /** Model ID for `model.default`. Typically equals `models[0].id`. */
    default: string;
    /** Value for `model.provider`. Omit to use the custom_provider name. */
    provider?: string;
  };
}

/** Hermes custom_provider protocol mode. Always written explicitly. */
/** 由 Rust 生成（REF-24） */
export type HermesApiMode =
  import("@/lib/api/bindings/provider_settings").HermesApiMode;

/** Default mode used when a provider has no stored value yet. */
export const HERMES_DEFAULT_API_MODE: HermesApiMode = "chat_completions";

/** Dropdown options for the API Mode selector. `labelKey` is looked up in i18n. */
export const hermesApiModes: Array<{
  value: HermesApiMode;
  labelKey: string;
}> = [
  { value: "chat_completions", labelKey: "hermes.form.apiModeChatCompletions" },
  {
    value: "anthropic_messages",
    labelKey: "hermes.form.apiModeAnthropicMessages",
  },
  { value: "codex_responses", labelKey: "hermes.form.apiModeCodexResponses" },
  {
    value: "bedrock_converse",
    labelKey: "hermes.form.apiModeBedrockConverse",
  },
];

export interface HermesProviderPreset {
  name: string;
  nameKey?: string;
  websiteUrl: string;
  apiKeyUrl?: string;
  settingsConfig: HermesProviderSettingsConfig;
  isOfficial?: boolean;
  isPartner?: boolean;
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string;
  category?: ProviderCategory;
  templateValues?: Record<string, TemplateValueConfig>;
  theme?: PresetTheme;
  icon?: string;
  iconColor?: string;
  isCustomTemplate?: boolean;
  /** Optional top-level `model:` defaults written on switch. */
  suggestedDefaults?: HermesSuggestedDefaults;
}

/** Hermes `custom_providers[]` entry, generated from Rust (REF-24); unknown
 * fields are preserved. */
export type HermesProviderSettingsConfig =
  import("@/lib/api/bindings/provider_settings").HermesSettings;

export const hermesProviderPresets: HermesProviderPreset[] =
  presetList<HermesProviderPreset>("hermes", [
    "Shengsuanyun",
    "Qiniu",
    "FennoAI",
    "ZetaAPI",
    "TeamoRouter",
    "Amux",
    "Code0",
    "NekoCode",
    "火山Agentplan",
    "BytePlus",
    "DouBaoSeed",
    "CCSub",
    "SubRouter",
    "Unity2.ai",
    "OpenRouter",
    "DeepSeek",
    {
      name: "Together AI",
      nameKey: "providerForm.presets.together",
      websiteUrl: "https://together.ai",
      apiKeyUrl: "https://api.together.ai/settings/api-keys",
      settingsConfig: {
        name: "together",
        base_url: "https://api.together.xyz/v1",
        api_key: "",
        api_mode: "chat_completions",
        models: [
          {
            id: "Qwen/Qwen3-Coder-480B-A35B-Instruct",
            name: "Qwen3 Coder 480B",
            context_length: 262144,
          },
          {
            id: "deepseek-ai/DeepSeek-V3.2",
            name: "DeepSeek V3.2",
            context_length: 64000,
          },
          {
            id: "meta-llama/Llama-4-Maverick-17B-128E-Instruct-FP8",
            name: "Llama 4 Maverick",
            context_length: 131072,
          },
        ],
      },
      category: "aggregator",
      icon: "together",
      iconColor: "#0F6FFF",
      suggestedDefaults: {
        model: {
          default: "Qwen/Qwen3-Coder-480B-A35B-Instruct",
          provider: "together",
        },
      },
    },
    {
      name: "Nous Research",
      websiteUrl: "https://nousresearch.com",
      apiKeyUrl: "https://portal.nousresearch.com/",
      settingsConfig: {
        name: "nous",
        base_url: "https://inference-api.nousresearch.com/v1",
        api_key: "",
        api_mode: "chat_completions",
        models: [
          {
            id: "Hermes-4-405B",
            name: "Hermes 4 405B",
            context_length: 131072,
          },
          {
            id: "Hermes-4-70B",
            name: "Hermes 4 70B",
            context_length: 131072,
          },
        ],
      },
      isOfficial: true,
      category: "official",
      icon: "hermes",
      iconColor: "#7C3AED",
      suggestedDefaults: {
        model: { default: "Hermes-4-405B", provider: "nous" },
      },
    },

    // ===== 以下为从 Claude 应用预设同步而来的供应商 =====
    // 字段映射：env.ANTHROPIC_BASE_URL → base_url；env.ANTHROPIC_AUTH_TOKEN → api_key；
    // apiFormat "anthropic"(默认) → api_mode "anthropic_messages"；
    // apiFormat "openai_chat" → api_mode "chat_completions"；
    // ANTHROPIC_MODEL / DEFAULT_HAIKU / SONNET / OPUS_MODEL 去重后塞进 models[]。
    "Zhipu GLM",
    "Zhipu GLM en",
    "Bailian",
    "Bailian For Coding",
    "Kimi",
    "Kimi For Coding",
    "StepFun",
    "ModelScope",
    "KAT-Coder",
    "Longcat",
    "MiniMax",
    "MiniMax en",
    "BaiLing",
    "AiHubMix",
    "CherryIN",
    "SiliconFlow",
    "SiliconFlow en",
    "DMXAPI",
    "PackyCode",
    "APIKEY.FUN",
    "APINebula",
    "AtlasCloud",
    "SudoCode",
    "Cubence",
    "ClaudeCN",
    "RunAPI",
    "AIGoCode",
    "RightCode",
    "AICodeMirror",
    "CrazyRouter",
    "SSSAiCode",
    "Compshare",
    "Compshare Coding Plan",
    "Micu",
    "ETok.ai",
    "E-FlowCode",
    "TheRouter",
    "Novita AI",
    "Nvidia",
    "PIPELLM",
    "Xiaomi MiMo",
    "Xiaomi MiMo Token Plan (China)",
  ]);
