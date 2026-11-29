/**
 * Hermes Agent provider presets configuration
 * Hermes uses custom_providers array in config.yaml
 */
import type { TemplateValueConfig } from "./claudeProviderPresets";
import {
  apiKeyTemplate,
  resolvePresets,
  type PresetSpec,
  type VendorPresetBase,
} from "./presets/resolve";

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

/** Vendor metadata (name, URLs, partner flags, icon, ...) comes from VendorPresetBase. */
export interface HermesProviderPreset extends VendorPresetBase {
  settingsConfig: HermesProviderSettingsConfig;
  templateValues?: Record<string, TemplateValueConfig>;
  isCustomTemplate?: boolean;
  /**
   * Optional top-level `model:` defaults written on switch. Presets that do
   * not set it get `{ default: models[0].id, provider: settingsConfig.name }`.
   */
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

/** `settingsConfig` for a Hermes custom_provider. */
function hermesSettings(
  name: string,
  baseUrl: string,
  models: HermesModel[],
  apiMode: HermesApiMode = "chat_completions",
): HermesProviderSettingsConfig {
  return { name, base_url: baseUrl, api_key: "", api_mode: apiMode, models };
}

/** Default suggestion: the first model under this provider. */
function withDefaultSuggestion(
  preset: HermesProviderPreset,
): HermesProviderPreset {
  const model = preset.settingsConfig.models?.[0]?.id;
  if (preset.suggestedDefaults || !model) return preset;
  return {
    ...preset,
    suggestedDefaults: {
      model: { default: model, provider: preset.settingsConfig.name },
    },
  };
}

const hermesProviderPresetsSpecs: PresetSpec<HermesProviderPreset>[] = [
  {
    vendorId: "shengsuanyun",
    settingsConfig: hermesSettings(
      "shengsuanyun",
      "https://router.shengsuanyun.com/api/v1",
      [{ id: "openai/gpt-5.5", name: "GPT-5.5" }],
    ),
  },
  {
    vendorId: "qiniu",
    settingsConfig: hermesSettings("qiniu", "https://api.qnaigc.com/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "fennoai",
    settingsConfig: hermesSettings("fenno", "https://api.fenno.ai/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "zetaapi",
    settingsConfig: hermesSettings("zetaapi", "https://api.zetaapi.ai/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "teamorouter",
    settingsConfig: hermesSettings(
      "teamorouter",
      "https://api.teamorouter.com/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5" }],
    ),
  },
  {
    vendorId: "amux",
    settingsConfig: hermesSettings("amux", "https://api.amux.ai/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "code0",
    settingsConfig: hermesSettings("code0", "https://code0.ai/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "nekocode",
    settingsConfig: hermesSettings("nekocode", "https://nekocode.ai/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "volcengine-agentplan",
    settingsConfig: hermesSettings(
      "ark_agentplan",
      "https://ark.cn-beijing.volces.com/api/coding",
      [{ id: "ark-code-latest", name: "Ark Code Latest" }],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "byteplus",
    settingsConfig: hermesSettings(
      "byteplus",
      "https://ark.ap-southeast.bytepluses.com/api/coding",
      [{ id: "ark-code-latest", name: "Ark Code Latest" }],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "doubaoseed",
    settingsConfig: hermesSettings(
      "doubao_seed",
      "https://ark.cn-beijing.volces.com/api/compatible",
      [{ id: "doubao-seed-2-1-pro-260628", name: "Doubao Seed 2.1 Pro" }],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "ccsub",
    settingsConfig: hermesSettings("ccsub", "https://www.ccsub.net/v1", [
      { id: "gpt-5.5", name: "GPT-5.5", context_length: 400000 },
    ]),
  },
  {
    vendorId: "subrouter",
    settingsConfig: hermesSettings("subrouter", "https://subrouter.ai/v1", [
      { id: "gpt-5.5", name: "GPT-5.5", context_length: 400000 },
    ]),
  },
  {
    vendorId: "unity2-ai",
    settingsConfig: hermesSettings("unity2", "https://api.unity2.ai/v1", [
      { id: "gpt-5.5", name: "GPT-5.5", context_length: 400000 },
    ]),
  },
  {
    vendorId: "openrouter",
    nameKey: "providerForm.presets.openrouter",
    settingsConfig: hermesSettings(
      "openrouter",
      "https://openrouter.ai/api/v1",
      [
        {
          id: "anthropic/claude-opus-4-8",
          name: "Claude Opus 4.8",
          context_length: 1000000,
        },
        {
          id: "anthropic/claude-sonnet-5",
          name: "Claude Sonnet 5",
          context_length: 1000000,
        },
        {
          id: "anthropic/claude-haiku-4-5",
          name: "Claude Haiku 4.5",
          context_length: 200000,
        },
        { id: "openai/gpt-5.5", name: "GPT-5.5", context_length: 400000 },
        {
          id: "google/gemini-3.5-flash",
          name: "Gemini 3.5 Flash",
          context_length: 1000000,
        },
      ],
    ),
    iconColor: "#6366F1",
  },
  {
    vendorId: "deepseek",
    nameKey: "providerForm.presets.deepseek",
    settingsConfig: hermesSettings("deepseek", "https://api.deepseek.com", [
      {
        id: "deepseek-v4-pro",
        name: "DeepSeek V4 Pro",
        context_length: 1000000,
      },
      {
        id: "deepseek-v4-flash",
        name: "DeepSeek V4 Flash",
        context_length: 1000000,
      },
    ]),
    iconColor: "#4D6BFE",
    suggestedDefaults: {
      model: { default: "deepseek-v4-flash", provider: "deepseek" },
    },
  },
  {
    vendorId: "together-ai",
    settingsConfig: hermesSettings("together", "https://api.together.xyz/v1", [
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
    ]),
  },
  {
    vendorId: "nous-research",
    settingsConfig: hermesSettings(
      "nous",
      "https://inference-api.nousresearch.com/v1",
      [
        { id: "Hermes-4-405B", name: "Hermes 4 405B", context_length: 131072 },
        { id: "Hermes-4-70B", name: "Hermes 4 70B", context_length: 131072 },
      ],
    ),
  },

  // ===== 以下为从 Claude 应用预设同步而来的供应商 =====
  // 字段映射：env.ANTHROPIC_BASE_URL → base_url；env.ANTHROPIC_AUTH_TOKEN → api_key；
  // apiFormat "anthropic"(默认) → api_mode "anthropic_messages"；
  // apiFormat "openai_chat" → api_mode "chat_completions"；
  // ANTHROPIC_MODEL / DEFAULT_HAIKU / SONNET / OPUS_MODEL 去重后塞进 models[]。
  {
    vendorId: "zhipu-glm",
    settingsConfig: hermesSettings(
      "zhipu_glm",
      "https://open.bigmodel.cn/api/coding/paas/v4",
      [{ id: "glm-5.1", name: "GLM-5.1" }],
    ),
  },
  {
    vendorId: "zhipu-glm-en",
    settingsConfig: hermesSettings(
      "zhipu_glm_en",
      "https://api.z.ai/api/coding/paas/v4",
      [{ id: "glm-5.1", name: "GLM-5.1" }],
    ),
  },
  {
    vendorId: "bailian",
    settingsConfig: hermesSettings(
      "bailian",
      "https://dashscope.aliyuncs.com/compatible-mode/v1",
      [
        { id: "qwen3-coder-plus", name: "Qwen3 Coder Plus" },
        { id: "qwen3-max", name: "Qwen3 Max" },
      ],
    ),
  },
  {
    vendorId: "bailian-for-coding",
    settingsConfig: hermesSettings(
      "bailian_coding",
      "https://coding.dashscope.aliyuncs.com/apps/anthropic",
      [
        { id: "qwen3-coder-plus", name: "Qwen3 Coder Plus" },
        { id: "qwen3-max", name: "Qwen3 Max" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "kimi",
    settingsConfig: hermesSettings("kimi", "https://api.moonshot.cn/v1", [
      { id: "kimi-k2.7-code", name: "Kimi K2.7 Code" },
    ]),
  },
  {
    vendorId: "kimi-for-coding",
    settingsConfig: hermesSettings(
      "kimi_coding",
      "https://api.kimi.com/coding/",
      [{ id: "kimi-for-coding", name: "Kimi For Coding" }],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "stepfun",
    websiteUrl: "https://platform.stepfun.ai",
    apiKeyUrl: "https://platform.stepfun.ai/interface-key",
    settingsConfig: hermesSettings("stepfun", "https://api.stepfun.ai/v1", [
      { id: "step-3.5-flash", name: "Step 3.5 Flash" },
    ]),
    iconColor: "#005AFF",
  },
  {
    vendorId: "modelscope",
    settingsConfig: hermesSettings(
      "modelscope",
      "https://api-inference.modelscope.cn/v1",
      [{ id: "ZhipuAI/GLM-5.1", name: "ZhipuAI / GLM-5.1" }],
    ),
  },
  {
    vendorId: "kat-coder",
    settingsConfig: hermesSettings(
      "kat_coder",
      "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/claude-code-proxy",
      [
        { id: "KAT-Coder-Pro V1", name: "KAT-Coder Pro V1" },
        { id: "KAT-Coder-Air V1", name: "KAT-Coder Air V1" },
      ],
      "anthropic_messages",
    ),
    templateValues: {
      ENDPOINT_ID: {
        label: "Vanchin Endpoint ID",
        placeholder: "ep-xxx-xxx",
        defaultValue: "",
        editorValue: "",
      },
    },
  },
  {
    vendorId: "longcat",
    settingsConfig: hermesSettings(
      "longcat",
      "https://api.longcat.chat/openai/v1",
      [{ id: "LongCat-2.0", name: "LongCat 2.0" }],
    ),
  },
  {
    vendorId: "minimax",
    settingsConfig: hermesSettings("minimax", "https://api.minimaxi.com/v1", [
      { id: "MiniMax-M2.7", name: "MiniMax M2.7" },
    ]),
  },
  {
    vendorId: "minimax-en",
    settingsConfig: hermesSettings("minimax_en", "https://api.minimax.io/v1", [
      { id: "MiniMax-M2.7", name: "MiniMax M2.7" },
    ]),
  },
  {
    vendorId: "bailing",
    settingsConfig: hermesSettings(
      "bailing",
      "https://api.tbox.cn/api/anthropic",
      [{ id: "Ling-2.5-1T", name: "Ling 2.5 1T" }],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "aihubmix",
    settingsConfig: hermesSettings("aihubmix", "https://aihubmix.com/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "cherryin",
    settingsConfig: hermesSettings(
      "cherryin",
      "https://open.cherryin.net",
      [
        { id: "anthropic/claude-opus-4.8", name: "Claude Opus 4.8" },
        { id: "anthropic/claude-sonnet-5", name: "Claude Sonnet 5" },
      ],
      "anthropic_messages",
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "siliconflow",
    settingsConfig: hermesSettings(
      "siliconflow",
      "https://api.siliconflow.cn/v1",
      [{ id: "Pro/MiniMaxAI/MiniMax-M2.7", name: "Pro / MiniMax M2.7" }],
    ),
  },
  {
    vendorId: "siliconflow-en",
    settingsConfig: hermesSettings(
      "siliconflow_en",
      "https://api.siliconflow.com/v1",
      [{ id: "MiniMaxAI/MiniMax-M2.7", name: "MiniMax M2.7" }],
    ),
  },
  {
    vendorId: "dmxapi",
    settingsConfig: hermesSettings("dmxapi", "https://www.dmxapi.cn/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
  },
  {
    vendorId: "packycode",
    settingsConfig: hermesSettings(
      "packycode",
      "https://www.packyapi.com",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "apikey-fun",
    settingsConfig: hermesSettings(
      "apikeyfun",
      "https://api.apikey.fun",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          context_length: 1000000,
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          context_length: 1000000,
        },
        {
          id: "claude-haiku-4-5",
          name: "Claude Haiku 4.5",
          context_length: 200000,
        },
      ],
      "anthropic_messages",
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "apinebula",
    settingsConfig: hermesSettings("apinebula", "https://apinebula.com/v1", [
      { id: "gpt-5.5", name: "GPT-5.5" },
    ]),
    endpointCandidates: undefined,
  },
  {
    vendorId: "atlascloud",
    settingsConfig: hermesSettings(
      "atlascloud",
      "https://api.atlascloud.ai/v1",
      [{ id: "zai-org/glm-5.1", name: "GLM 5.1" }],
    ),
  },
  {
    vendorId: "sudocode",
    settingsConfig: hermesSettings(
      "sudocode",
      "https://api.sudocode.chat/v1",
      [{ id: "gpt-5.6-sol", name: "GPT-5.6 Sol" }],
      "codex_responses",
    ),
  },
  {
    vendorId: "cubence",
    settingsConfig: hermesSettings(
      "cubence",
      "https://api.cubence.com",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "claudecn",
    settingsConfig: hermesSettings(
      "claudecn",
      "https://claudecn.top",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: { default: "claude-sonnet-5", provider: "claudecn" },
    },
  },
  {
    vendorId: "runapi",
    settingsConfig: hermesSettings(
      "runapi",
      "https://runapi.co",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: { default: "claude-sonnet-5", provider: "runapi" },
    },
  },
  {
    vendorId: "aigocode",
    settingsConfig: hermesSettings(
      "aigocode",
      "https://api.aigocode.com",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "rightcode",
    settingsConfig: hermesSettings(
      "rightcode",
      "https://www.right.codes/claude",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "aicodemirror",
    settingsConfig: hermesSettings(
      "aicodemirror",
      "https://api.aicodemirror.com/api/claudecode",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "crazyrouter",
    settingsConfig: hermesSettings(
      "crazyrouter",
      "https://cn.crazyrouter.com",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "sssaicode",
    settingsConfig: hermesSettings(
      "sssaicode",
      "https://node-hk.sssaicodeapi.com/api",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "compshare",
    settingsConfig: hermesSettings(
      "compshare",
      "https://api.modelverse.cn/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5" }],
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "compshare-coding-plan",
    settingsConfig: hermesSettings(
      "compshare_coding",
      "https://cp.compshare.cn/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5" }],
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "micu",
    settingsConfig: hermesSettings(
      "micu",
      "https://www.micuapi.ai",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "etok-ai",
    settingsConfig: hermesSettings(
      "etok",
      "https://api.etok.ai",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "e-flowcode",
    settingsConfig: hermesSettings(
      "eflowcode",
      "https://e-flowcode.cc",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "therouter",
    settingsConfig: hermesSettings("therouter", "https://api.therouter.ai/v1", [
      { id: "openai/gpt-5.5", name: "GPT-5.5" },
      { id: "openai/gpt-5.4-mini", name: "GPT-5.4 mini" },
      { id: "openai/gpt-5.4-nano", name: "GPT-5.4 nano" },
    ]),
    endpointCandidates: undefined,
  },
  {
    vendorId: "novita-ai",
    settingsConfig: hermesSettings(
      "novita",
      "https://api.novita.ai/v3/openai",
      [{ id: "zai-org/glm-5.1", name: "Zai-Org / GLM-5.1" }],
    ),
  },
  {
    vendorId: "nvidia",
    settingsConfig: hermesSettings(
      "nvidia",
      "https://integrate.api.nvidia.com",
      [{ id: "moonshotai/kimi-k2.5", name: "Moonshot Kimi K2.5" }],
    ),
  },
  {
    vendorId: "pipellm",
    settingsConfig: hermesSettings(
      "pipellm",
      "https://cc-api.pipellm.ai",
      [
        { id: "claude-opus-4-8", name: "Claude Opus 4.8" },
        { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
        { id: "claude-haiku-4-5-20251001", name: "Claude Haiku 4.5" },
      ],
      "anthropic_messages",
    ),
  },
  {
    vendorId: "xiaomi-mimo",
    settingsConfig: hermesSettings(
      "xiaomi_mimo",
      "https://api.xiaomimimo.com/v1",
      [{ id: "mimo-v2.5-pro", name: "MiMo v2.5 Pro" }],
    ),
  },
  {
    vendorId: "xiaomi-mimo-token-plan-china",
    settingsConfig: hermesSettings(
      "xiaomi_mimo_token_plan",
      "https://token-plan-cn.xiaomimimo.com/v1",
      [
        { id: "mimo-v2.5-pro", name: "MiMo v2.5 Pro" },
        { id: "mimo-v2.5", name: "MiMo v2.5" },
      ],
    ),
  },
];

export const hermesProviderPresets: HermesProviderPreset[] = resolvePresets(
  "hermes",
  hermesProviderPresetsSpecs,
).map(withDefaultSuggestion);
