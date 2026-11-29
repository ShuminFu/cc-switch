/**
 * Hermes Agent provider presets configuration
 * Hermes uses custom_providers array in config.yaml
 */
import type { ProviderCategory } from "../types";
import type { PresetTheme, TemplateValueConfig } from "./claudeProviderPresets";
import {
  apiKeyTemplateValues,
  buildHermesPreset,
  VENDORS,
  type AppPresetFields,
  vendorBaseUrl,
  type VendorMeta,
} from "./vendors";
import { resolvePresetModel, type PresetModelRef } from "./presetModels";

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
  if (!settingsConfig || typeof settingsConfig !== "object") {
    return false;
  }
  const marker = (settingsConfig as Record<string, unknown>)[
    HERMES_PROVIDER_SOURCE_FIELD
  ];
  return marker === HERMES_PROVIDER_SOURCE_DICT;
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
 */
export interface HermesModel {
  /** Model ID — becomes the YAML key and the value written to top-level model.default. */
  id: string;
  /** Optional display label (UI only, not serialized to YAML). */
  name?: string;
  /** Override the auto-detected context window. */
  context_length?: number;
}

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
export type HermesApiMode =
  | "chat_completions"
  | "anthropic_messages"
  | "codex_responses"
  | "bedrock_converse";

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

export interface HermesProviderSettingsConfig {
  name: string;
  base_url?: string;
  api_key?: string;
  api_mode?: HermesApiMode;
  /** UI-side ordered list; serialized to YAML as a dict keyed by id. */
  models?: HermesModel[];
  /** Delay in seconds between consecutive requests to this provider. */
  rate_limit_delay?: number;
  [key: string]: unknown;
}

/** Fields of a Hermes preset template (CCS-212). */
type HermesPresetOptions = Omit<
  AppPresetFields<HermesProviderPreset>,
  "settingsConfig" | "suggestedDefaults"
> & {
  /** custom_providers[].name, also suggested as `model.provider`. */
  provider: string;
  /**
   * Defaults to the vendor's base URL (`/v1` endpoint unless the API mode is
   * `anthropic_messages`).
   */
  baseUrl?: string;
  models: PresetModelRef<HermesModel>[];
  /** Defaults to `chat_completions`. */
  apiMode?: HermesApiMode;
  /** `model.default`; defaults to the first model. */
  defaultModel?: string;
};

/**
 * Hermes custom provider `provider` (also suggested as `model.provider`) at
 * `baseUrl` with an empty API key; models are resolved from the shared model
 * table and the first one is suggested as `model.default`.
 */
function hermesPreset(
  vendor: VendorMeta,
  {
    provider,
    baseUrl,
    models,
    apiMode = "chat_completions",
    defaultModel,
    ...fields
  }: HermesPresetOptions,
): HermesProviderPreset {
  const resolved = models.map((model) =>
    resolvePresetModel<HermesModel>(model),
  );
  return buildHermesPreset(vendor, {
    ...fields,
    settingsConfig: {
      name: provider,
      base_url:
        baseUrl ?? vendorBaseUrl(vendor, apiMode !== "anthropic_messages"),
      api_key: "",
      api_mode: apiMode,
      models: resolved,
    },
    suggestedDefaults: {
      model: { default: defaultModel ?? resolved[0].id, provider },
    },
  });
}

/** Claude Opus / Sonnet / Haiku over the Anthropic Messages API. */
const CLAUDE_TRIO = {
  apiMode: "anthropic_messages",
  models: ["claude-opus-4-8", "claude-sonnet-5", "claude-haiku-4-5-20251001"],
} satisfies Partial<HermesPresetOptions>;

export const hermesProviderPresets: HermesProviderPreset[] = [
  hermesPreset(VENDORS.shengsuanyun, {
    provider: "shengsuanyun",
    models: ["openai/gpt-5.5"],
  }),
  hermesPreset(VENDORS.qiniu, { provider: "qiniu", models: ["gpt-5.5"] }),
  hermesPreset(VENDORS.fennoai, { provider: "fenno", models: ["gpt-5.5"] }),
  hermesPreset(VENDORS.zetaapi, { provider: "zetaapi", models: ["gpt-5.5"] }),
  hermesPreset(VENDORS.teamorouter, {
    provider: "teamorouter",
    models: ["gpt-5.5"],
  }),
  hermesPreset(VENDORS.amux, { provider: "amux", models: ["gpt-5.5"] }),
  hermesPreset(VENDORS.code0, { provider: "code0", models: ["gpt-5.5"] }),
  hermesPreset(VENDORS.nekocode, { provider: "nekocode", models: ["gpt-5.5"] }),
  hermesPreset(VENDORS.huoshan, {
    provider: "ark_agentplan",
    apiMode: "anthropic_messages",
    models: ["ark-code-latest"],
  }),
  hermesPreset(VENDORS.byteplus, {
    provider: "byteplus",
    apiMode: "anthropic_messages",
    models: ["ark-code-latest"],
  }),
  hermesPreset(VENDORS.doubaoseed, {
    provider: "doubao_seed",
    apiMode: "anthropic_messages",
    models: ["doubao-seed-2-1-pro-260628"],
  }),
  hermesPreset(VENDORS.ccsub, {
    provider: "ccsub",
    models: [{ id: "gpt-5.5", context_length: 400000 }],
  }),
  hermesPreset(VENDORS.subrouter, {
    provider: "subrouter",
    models: [{ id: "gpt-5.5", context_length: 400000 }],
  }),
  hermesPreset(VENDORS.unity2Ai, {
    provider: "unity2",
    models: [{ id: "gpt-5.5", context_length: 400000 }],
  }),
  hermesPreset(VENDORS.openrouter, {
    provider: "openrouter",
    models: [
      {
        id: "anthropic/claude-opus-4-8",
        name: "Claude Opus 4.8",
        context_length: 1000000,
      },
      { id: "anthropic/claude-sonnet-5", context_length: 1000000 },
      {
        id: "anthropic/claude-haiku-4-5",
        name: "Claude Haiku 4.5",
        context_length: 200000,
      },
      { id: "openai/gpt-5.5", context_length: 400000 },
      { id: "google/gemini-3.5-flash", context_length: 1000000 },
    ],
    nameKey: "providerForm.presets.openrouter",
    iconColor: "#6366F1",
  }),
  hermesPreset(VENDORS.deepseek, {
    provider: "deepseek",
    baseUrl: "https://api.deepseek.com",
    models: [
      { id: "deepseek-v4-pro", context_length: 1000000 },
      { id: "deepseek-v4-flash", context_length: 1000000 },
    ],
    defaultModel: "deepseek-v4-flash",
    nameKey: "providerForm.presets.deepseek",
    apiKeyUrl: "https://platform.deepseek.com/api_keys",
    iconColor: "#4D6BFE",
  }),
  hermesPreset(
    {
      name: "Together AI",
      nameKey: "providerForm.presets.together",
      websiteUrl: "https://together.ai",
      apiKeyUrl: "https://api.together.ai/settings/api-keys",
      category: "aggregator",
      icon: "together",
      iconColor: "#0F6FFF",
    },
    {
      provider: "together",
      baseUrl: "https://api.together.xyz/v1",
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
  ),
  hermesPreset(
    {
      name: "Nous Research",
      websiteUrl: "https://nousresearch.com",
      apiKeyUrl: "https://portal.nousresearch.com/",
      isOfficial: true,
      category: "official",
      icon: "hermes",
      iconColor: "#7C3AED",
    },
    {
      provider: "nous",
      baseUrl: "https://inference-api.nousresearch.com/v1",
      models: [
        { id: "Hermes-4-405B", name: "Hermes 4 405B", context_length: 131072 },
        { id: "Hermes-4-70B", name: "Hermes 4 70B", context_length: 131072 },
      ],
    },
  ),
  // ===== 以下为从 Claude 应用预设同步而来的供应商 =====
  // 字段映射：env.ANTHROPIC_BASE_URL → base_url；env.ANTHROPIC_AUTH_TOKEN → api_key；
  // apiFormat "anthropic"(默认) → api_mode "anthropic_messages"；
  // apiFormat "openai_chat" → api_mode "chat_completions"；
  // ANTHROPIC_MODEL / DEFAULT_HAIKU / SONNET / OPUS_MODEL 去重后塞进 models[]。
  hermesPreset(VENDORS.zhipuGlm, {
    provider: "zhipu_glm",
    baseUrl: "https://open.bigmodel.cn/api/coding/paas/v4",
    models: ["glm-5.1"],
  }),
  hermesPreset(VENDORS.zhipuGlmEn, {
    provider: "zhipu_glm_en",
    baseUrl: "https://api.z.ai/api/coding/paas/v4",
    models: ["glm-5.1"],
  }),
  hermesPreset(VENDORS.bailian, {
    provider: "bailian",
    models: ["qwen3-coder-plus", "qwen3-max"],
  }),
  hermesPreset(VENDORS.bailianForCoding, {
    provider: "bailian_coding",
    apiMode: "anthropic_messages",
    models: ["qwen3-coder-plus", "qwen3-max"],
  }),
  hermesPreset(VENDORS.kimi, { provider: "kimi", models: ["kimi-k2.7-code"] }),
  hermesPreset(VENDORS.kimiForCoding, {
    provider: "kimi_coding",
    apiMode: "anthropic_messages",
    models: ["kimi-for-coding"],
  }),
  hermesPreset(
    {
      name: "StepFun",
      websiteUrl: "https://platform.stepfun.ai",
      apiKeyUrl: "https://platform.stepfun.ai/interface-key",
      category: "cn_official",
      icon: "stepfun",
      iconColor: "#005AFF",
    },
    {
      provider: "stepfun",
      baseUrl: "https://api.stepfun.ai/v1",
      models: ["step-3.5-flash"],
    },
  ),
  hermesPreset(VENDORS.modelscope, {
    provider: "modelscope",
    models: [{ id: "ZhipuAI/GLM-5.1", name: "ZhipuAI / GLM-5.1" }],
  }),
  hermesPreset(VENDORS.katCoder, {
    provider: "kat_coder",
    apiMode: "anthropic_messages",
    models: [
      { id: "KAT-Coder-Pro V1", name: "KAT-Coder Pro V1" },
      { id: "KAT-Coder-Air V1", name: "KAT-Coder Air V1" },
    ],
    templateValues: {
      ENDPOINT_ID: {
        label: "Vanchin Endpoint ID",
        placeholder: "ep-xxx-xxx",
        defaultValue: "",
        editorValue: "",
      },
    },
  }),
  hermesPreset(VENDORS.longcat, {
    provider: "longcat",
    models: ["LongCat-2.0"],
  }),
  hermesPreset(VENDORS.minimax, {
    provider: "minimax",
    models: ["MiniMax-M2.7"],
  }),
  hermesPreset(VENDORS.minimaxEn, {
    provider: "minimax_en",
    models: ["MiniMax-M2.7"],
  }),
  hermesPreset(VENDORS.bailing, {
    provider: "bailing",
    apiMode: "anthropic_messages",
    models: ["Ling-2.5-1T"],
  }),
  hermesPreset(VENDORS.aihubmix, {
    provider: "aihubmix",
    models: ["gpt-5.5"],
    apiKeyUrl: "https://aihubmix.com",
    icon: "aihubmix",
    iconColor: "#006FFB",
  }),
  hermesPreset(VENDORS.cherryin, {
    provider: "cherryin",
    apiMode: "anthropic_messages",
    models: ["anthropic/claude-opus-4.8", "anthropic/claude-sonnet-5"],
  }),
  hermesPreset(VENDORS.siliconflow, {
    provider: "siliconflow",
    models: [{ id: "Pro/MiniMaxAI/MiniMax-M2.7", name: "Pro / MiniMax M2.7" }],
  }),
  hermesPreset(VENDORS.siliconflowEn, {
    provider: "siliconflow_en",
    models: ["MiniMaxAI/MiniMax-M2.7"],
  }),
  hermesPreset(VENDORS.dmxapi, {
    provider: "dmxapi",
    models: ["gpt-5.5"],
    apiKeyUrl: "https://www.dmxapi.cn",
  }),
  hermesPreset(VENDORS.packycode, { provider: "packycode", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.apikeyFun, {
    provider: "apikeyfun",
    apiMode: "anthropic_messages",
    models: [
      { id: "claude-opus-4-8", context_length: 1000000 },
      { id: "claude-sonnet-5", context_length: 1000000 },
      { id: "claude-haiku-4-5", context_length: 200000 },
    ],
  }),
  hermesPreset(VENDORS.apinebula, {
    provider: "apinebula",
    models: ["gpt-5.5"],
  }),
  hermesPreset(VENDORS.atlascloud, {
    provider: "atlascloud",
    models: ["zai-org/glm-5.1"],
  }),
  hermesPreset(VENDORS.sudocode, {
    provider: "sudocode",
    apiMode: "codex_responses",
    models: ["gpt-5.6-sol"],
  }),
  hermesPreset(VENDORS.cubence, { provider: "cubence", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.claudecn, {
    provider: "claudecn",
    apiMode: "anthropic_messages",
    models: ["claude-opus-4-8", "claude-sonnet-5", "claude-haiku-4-5"],
    defaultModel: "claude-sonnet-5",
    templateValues: apiKeyTemplateValues(),
  }),
  hermesPreset(VENDORS.runapi, {
    provider: "runapi",
    apiMode: "anthropic_messages",
    models: ["claude-opus-4-8", "claude-sonnet-5", "claude-haiku-4-5"],
    defaultModel: "claude-sonnet-5",
    templateValues: apiKeyTemplateValues(),
  }),
  hermesPreset(VENDORS.aigocode, { provider: "aigocode", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.rightcode, { provider: "rightcode", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.aicodemirror, {
    provider: "aicodemirror",
    ...CLAUDE_TRIO,
    category: "third_party",
  }),
  hermesPreset(VENDORS.crazyrouter, {
    provider: "crazyrouter",
    ...CLAUDE_TRIO,
    category: "third_party",
  }),
  hermesPreset(VENDORS.sssaicode, { provider: "sssaicode", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.compshare, {
    provider: "compshare",
    models: ["gpt-5.5"],
  }),
  hermesPreset(VENDORS.compshareCodingPlan, {
    provider: "compshare_coding",
    models: ["gpt-5.5"],
  }),
  hermesPreset(VENDORS.micu, { provider: "micu", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.etokAi, { provider: "etok", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.eFlowcode, { provider: "eflowcode", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.therouter, {
    provider: "therouter",
    models: [
      "openai/gpt-5.5",
      { id: "openai/gpt-5.4-mini", name: "GPT-5.4 mini" },
      { id: "openai/gpt-5.4-nano", name: "GPT-5.4 nano" },
    ],
  }),
  hermesPreset(VENDORS.novitaAi, {
    provider: "novita",
    baseUrl: "https://api.novita.ai/v3/openai",
    models: [{ id: "zai-org/glm-5.1", name: "Zai-Org / GLM-5.1" }],
  }),
  hermesPreset(VENDORS.nvidia, {
    provider: "nvidia",
    baseUrl: "https://integrate.api.nvidia.com",
    models: [{ id: "moonshotai/kimi-k2.5", name: "Moonshot Kimi K2.5" }],
  }),
  hermesPreset(VENDORS.pipellm, { provider: "pipellm", ...CLAUDE_TRIO }),
  hermesPreset(VENDORS.xiaomiMimo, {
    provider: "xiaomi_mimo",
    models: [{ id: "mimo-v2.5-pro", name: "MiMo v2.5 Pro" }],
  }),
  hermesPreset(VENDORS.xiaomiMimoTokenPlanChina, {
    provider: "xiaomi_mimo_token_plan",
    models: [
      { id: "mimo-v2.5-pro", name: "MiMo v2.5 Pro" },
      { id: "mimo-v2.5", name: "MiMo v2.5" },
    ],
  }),
];
