/**
 * OpenClaw provider presets configuration
 * OpenClaw uses models.providers structure with custom provider configs
 */
import type {
  ProviderCategory,
  OpenClawProviderConfig,
  OpenClawDefaultModel,
  OpenClawModel,
} from "../types";
import type { PresetTheme, TemplateValueConfig } from "./claudeProviderPresets";
import {
  apiKeyTemplateValues,
  baseUrlTemplateValues,
  buildOpenClawPreset,
  VENDORS,
  type AppPresetFields,
  vendorBaseUrl,
  type VendorMeta,
} from "./vendors";
import {
  resolveOpenClawPresetModel,
  type PresetModelRef,
} from "./presetModels";

/** Suggested default model configuration for a preset */
export interface OpenClawSuggestedDefaults {
  /** Default model config to apply (agents.defaults.model) */
  model?: OpenClawDefaultModel;
  /** Model catalog entries to add (agents.defaults.models) */
  modelCatalog?: Record<string, { alias?: string }>;
}

export interface OpenClawProviderPreset {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  apiKeyUrl?: string;
  /** OpenClaw settings_config structure */
  settingsConfig: OpenClawProviderConfig;
  isOfficial?: boolean;
  isPartner?: boolean;
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string;
  category?: ProviderCategory;
  /** Template variable definitions */
  templateValues?: Record<string, TemplateValueConfig>;
  /** Visual theme config */
  theme?: PresetTheme;
  /** Icon name */
  icon?: string;
  /** Icon color */
  iconColor?: string;
  /** Mark as custom template (for UI distinction) */
  isCustomTemplate?: boolean;
  /** Suggested default model configuration */
  suggestedDefaults?: OpenClawSuggestedDefaults;
}

function rebaseOpenClawModelRef(modelRef: string, providerKey: string): string {
  const slashIndex = modelRef.indexOf("/");
  return slashIndex === -1
    ? `${providerKey}/${modelRef}`
    : `${providerKey}${modelRef.slice(slashIndex)}`;
}

/**
 * OpenClaw default model refs are stored as "<provider-key>/<model-id>".
 * Presets carry stable built-in keys for display/tests, but the real key is
 * chosen in the add-provider form, so rewrite refs right before submission.
 */
export function rebaseOpenClawSuggestedDefaults(
  defaults: OpenClawSuggestedDefaults,
  providerKey: string,
): OpenClawSuggestedDefaults {
  const key = providerKey.trim();
  if (!key) return defaults;

  return {
    model: defaults.model
      ? {
          ...defaults.model,
          primary: rebaseOpenClawModelRef(defaults.model.primary, key),
          fallbacks: defaults.model.fallbacks?.map((modelRef) =>
            rebaseOpenClawModelRef(modelRef, key),
          ),
        }
      : undefined,
    modelCatalog: defaults.modelCatalog
      ? Object.fromEntries(
          Object.entries(defaults.modelCatalog).map(([modelRef, entry]) => [
            rebaseOpenClawModelRef(modelRef, key),
            entry,
          ]),
        )
      : undefined,
  };
}

/**
 * OpenClaw API protocol options
 * @see https://github.com/openclaw/openclaw/blob/main/docs/gateway/configuration.md
 */
export const openclawApiProtocols = [
  { value: "openai-completions", label: "OpenAI Completions" },
  { value: "openai-responses", label: "OpenAI Responses" },
  { value: "anthropic-messages", label: "Anthropic Messages" },
  { value: "google-generative-ai", label: "Google Generative AI" },
  { value: "bedrock-converse-stream", label: "AWS Bedrock" },
] as const;

/** Fields of an OpenClaw preset template (CCS-212). */
type OpenClawPresetOptions = Omit<
  AppPresetFields<OpenClawProviderPreset>,
  "settingsConfig" | "suggestedDefaults"
> & {
  /** Built-in provider key that prefixes the suggested model refs. */
  providerKey: string;
  /**
   * Defaults to the vendor's base URL (`/v1` endpoint unless the API is
   * `anthropic-messages`).
   */
  baseUrl?: string;
  models: PresetModelRef<OpenClawModel>[];
  /** Defaults to `openai-completions`. */
  api?: string;
  /** Primary model id; defaults to the first model. */
  primary?: string;
  /** Fallback model ids. */
  fallbacks?: string[];
  /**
   * Model catalog entries: model id -> alias, or the aliases of all models
   * in order.
   */
  aliases?: Record<string, string> | string[];
};

/**
 * OpenClaw provider at `baseUrl` with an empty API key and the API key
 * template value. Models are resolved from the shared model table; the
 * suggested default model and catalog refs are prefixed with `providerKey`.
 */
function openclawPreset(
  vendor: VendorMeta,
  {
    providerKey,
    baseUrl,
    models,
    api = "openai-completions",
    primary,
    fallbacks,
    aliases,
    ...fields
  }: OpenClawPresetOptions,
): OpenClawProviderPreset {
  const resolved = models.map(resolveOpenClawPresetModel);
  const ref = (id: string) => `${providerKey}/${id}`;
  return buildOpenClawPreset(vendor, {
    templateValues: apiKeyTemplateValues(),
    ...fields,
    settingsConfig: {
      baseUrl: baseUrl ?? vendorBaseUrl(vendor, api !== "anthropic-messages"),
      apiKey: "",
      api,
      models: resolved,
    },
    suggestedDefaults: {
      model: {
        primary: ref(primary ?? resolved[0].id),
        ...(fallbacks && { fallbacks: fallbacks.map(ref) }),
      },
      ...(aliases && {
        modelCatalog: Object.fromEntries(
          (Array.isArray(aliases)
            ? aliases.map((alias, i) => [resolved[i].id, alias])
            : Object.entries(aliases)
          ).map(([id, alias]) => [ref(id), { alias }]),
        ),
      }),
    },
  });
}

/** Claude Opus with a Sonnet fallback over the Anthropic Messages API. */
const CLAUDE_OPUS_SONNET = {
  api: "anthropic-messages",
  models: ["claude-opus-4-8", "claude-sonnet-5"],
  fallbacks: ["claude-sonnet-5"],
  aliases: ["Opus", "Sonnet"],
} satisfies Partial<OpenClawPresetOptions>;

/** Claude Opus only, over the Anthropic Messages API. */
const CLAUDE_OPUS = {
  api: "anthropic-messages",
  models: ["claude-opus-4-8"],
  aliases: ["Opus"],
} satisfies Partial<OpenClawPresetOptions>;

/** GPT-5.5 over an OpenAI-compatible API. */
const GPT_5_5 = {
  models: ["gpt-5.5"],
  aliases: ["GPT-5.5"],
} satisfies Partial<OpenClawPresetOptions>;

/**
 * OpenClaw provider presets list
 */
export const openclawProviderPresets: OpenClawProviderPreset[] = [
  openclawPreset(VENDORS.shengsuanyun, {
    providerKey: "shengsuanyun",
    api: "anthropic-messages",
    models: ["anthropic/claude-opus-4.8", "anthropic/claude-sonnet-5"],
    fallbacks: ["anthropic/claude-sonnet-5"],
    aliases: ["Opus", "Sonnet"],
  }),
  openclawPreset(VENDORS.huoshan, {
    providerKey: "ark_agentplan",
    baseUrl: "https://ark.cn-beijing.volces.com/api/coding/v3",
    models: ["ark-code-latest"],
    aliases: ["Ark Code"],
  }),
  openclawPreset(VENDORS.byteplus, {
    providerKey: "byteplus",
    baseUrl: "https://ark.ap-southeast.bytepluses.com/api/coding/v3",
    models: ["ark-code-latest"],
    aliases: ["Ark Code"],
  }),
  openclawPreset(VENDORS.doubaoseed, {
    providerKey: "doubaoseed",
    baseUrl: "https://ark.cn-beijing.volces.com/api/v3",
    models: [
      {
        id: "doubao-seed-2-1-pro-260628",
        name: "DouBao Seed 2.1 Pro",
        contextWindow: 262144,
        cost: { input: 0.84, output: 4.2 },
      },
    ],
    aliases: ["DouBao"],
  }),
  openclawPreset(VENDORS.ccsub, {
    providerKey: "ccsub",
    models: [
      { id: "gpt-5.5", contextWindow: 400000, cost: { input: 5, output: 15 } },
    ],
    aliases: ["GPT-5.5"],
  }),
  openclawPreset(VENDORS.subrouter, { providerKey: "subrouter", ...GPT_5_5 }),
  openclawPreset(VENDORS.qiniu, { providerKey: "qiniu", ...GPT_5_5 }),
  openclawPreset(VENDORS.fennoai, { providerKey: "fenno", ...GPT_5_5 }),
  openclawPreset(VENDORS.zetaapi, { providerKey: "zetaapi", ...GPT_5_5 }),
  openclawPreset(VENDORS.teamorouter, {
    providerKey: "teamorouter",
    ...GPT_5_5,
  }),
  openclawPreset(VENDORS.amux, { providerKey: "amux", ...GPT_5_5 }),
  openclawPreset(VENDORS.code0, { providerKey: "code0", ...GPT_5_5 }),
  openclawPreset(VENDORS.nekocode, { providerKey: "nekocode", ...GPT_5_5 }),
  openclawPreset(VENDORS.unity2Ai, {
    providerKey: "unity2",
    models: [
      { id: "gpt-5.5", contextWindow: 400000, cost: { input: 5, output: 15 } },
    ],
    aliases: ["GPT-5.5"],
  }),
  // ========== Chinese Officials ==========
  openclawPreset(VENDORS.deepseek, {
    providerKey: "deepseek",
    baseUrl: "https://api.deepseek.com/v1",
    models: [
      {
        id: "deepseek-v4-pro",
        contextWindow: 1000000,
        cost: { input: 1.68, output: 3.36 },
      },
      {
        id: "deepseek-v4-flash",
        contextWindow: 1000000,
        cost: { input: 0.14, output: 0.28 },
      },
    ],
    primary: "deepseek-v4-flash",
    fallbacks: ["deepseek-v4-pro"],
    aliases: { "deepseek-v4-flash": "Flash", "deepseek-v4-pro": "Pro" },
    apiKeyUrl: "https://platform.deepseek.com/api_keys",
    iconColor: "#1E88E5",
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  openclawPreset(VENDORS.zhipuGlm, {
    providerKey: "zhipu",
    baseUrl: "https://open.bigmodel.cn/api/coding/paas/v4",
    models: ["glm-5.1"],
    aliases: ["GLM"],
    templateValues: baseUrlTemplateValues(
      "https://open.bigmodel.cn/api/coding/paas/v4",
    ),
  }),
  openclawPreset(VENDORS.zhipuGlmEn, {
    providerKey: "zhipu-en",
    baseUrl: "https://api.z.ai/api/coding/paas/v4",
    models: ["glm-5.1"],
    aliases: ["GLM"],
    templateValues: baseUrlTemplateValues(
      "https://api.z.ai/api/coding/paas/v4",
    ),
  }),
  openclawPreset(
    {
      name: "Qwen Coder",
      websiteUrl: "https://bailian.console.aliyun.com",
      apiKeyUrl: "https://bailian.console.aliyun.com/#/api-key",
      category: "cn_official",
      icon: "qwen",
      iconColor: "#FF6A00",
    },
    {
      providerKey: "qwen",
      baseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1",
      models: [
        {
          id: "qwen3.5-plus",
          name: "Qwen3.5 Plus",
          contextWindow: 32000,
          cost: { input: 0.002, output: 0.006 },
        },
      ],
      aliases: ["Qwen"],
      templateValues: baseUrlTemplateValues(
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "sk-...",
      ),
    },
  ),
  openclawPreset(VENDORS.kimi, {
    providerKey: "kimi",
    models: [
      {
        id: "kimi-k2.7-code",
        contextWindow: 262144,
        cost: { input: 0.002, output: 0.006 },
      },
    ],
    aliases: ["Kimi"],
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    templateValues: baseUrlTemplateValues(
      "https://api.moonshot.cn/v1",
      "sk-...",
    ),
  }),
  openclawPreset(VENDORS.kimiForCoding, {
    providerKey: "kimi-coding",
    baseUrl: "https://api.kimi.com/v1",
    models: [
      {
        id: "kimi-for-coding",
        contextWindow: 131072,
        cost: { input: 0.002, output: 0.006 },
      },
    ],
    aliases: ["Kimi"],
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    templateValues: baseUrlTemplateValues("https://api.kimi.com/v1", "sk-..."),
  }),
  openclawPreset(
    {
      name: "StepFun",
      websiteUrl: "https://platform.stepfun.com/step-plan",
      apiKeyUrl: "https://platform.stepfun.com/interface-key",
      category: "cn_official",
      icon: "stepfun",
      iconColor: "#16D6D2",
    },
    {
      providerKey: "stepfun",
      baseUrl: "https://api.stepfun.com/step_plan/v1",
      models: ["step-3.5-flash-2603", "step-3.5-flash"],
      aliases: ["StepFun", "StepFun Flash"],
      templateValues: baseUrlTemplateValues(
        "https://api.stepfun.com/step_plan/v1",
        "step-...",
      ),
    },
  ),
  openclawPreset(VENDORS.stepfunEn, {
    providerKey: "stepfun-en",
    models: ["step-3.5-flash-2603", "step-3.5-flash"],
    aliases: ["StepFun", "StepFun Flash"],
    templateValues: baseUrlTemplateValues(
      "https://api.stepfun.ai/step_plan/v1",
      "step-...",
    ),
  }),
  openclawPreset(VENDORS.minimax, {
    providerKey: "minimax",
    models: ["MiniMax-M2.7"],
    aliases: ["MiniMax"],
  }),
  openclawPreset(VENDORS.minimaxEn, {
    providerKey: "minimax-en",
    models: ["MiniMax-M2.7"],
    aliases: ["MiniMax"],
  }),
  openclawPreset(VENDORS.katCoder, {
    providerKey: "katcoder",
    baseUrl:
      "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
    models: [
      {
        id: "KAT-Coder-Pro",
        contextWindow: 128000,
        cost: { input: 0.002, output: 0.006 },
      },
    ],
    aliases: ["KAT-Coder"],
    templateValues: {
      baseUrl: {
        label: "Base URL",
        placeholder:
          "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
        defaultValue:
          "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
        editorValue: "",
      },
      ENDPOINT_ID: { label: "Endpoint ID", placeholder: "", editorValue: "" },
      apiKey: { label: "API Key", placeholder: "", editorValue: "" },
    },
  }),
  buildOpenClawPreset(VENDORS.longcat, {
    settingsConfig: {
      baseUrl: "https://api.longcat.chat/openai/v1",
      apiKey: "",
      api: "openai-completions",
      authHeader: true,
      models: [
        {
          id: "LongCat-2.0",
          name: "LongCat 2.0",
          reasoning: false,
          input: ["text"],
          contextWindow: 1048576,
          maxTokens: 131072,
          compat: { maxTokensField: "max_tokens" },
          cost: { input: 0.001, output: 0.004 },
        },
      ],
    },
    templateValues: {
      baseUrl: {
        label: "Base URL",
        placeholder: "https://api.longcat.chat/openai/v1",
        defaultValue: "https://api.longcat.chat/openai/v1",
        editorValue: "",
      },
      apiKey: {
        label: "API Key",
        placeholder: "",
        editorValue: "",
      },
    },
    suggestedDefaults: {
      model: { primary: "longcat/LongCat-2.0" },
      modelCatalog: { "longcat/LongCat-2.0": { alias: "LongCat" } },
    },
  }),
  openclawPreset(VENDORS.bailing, {
    providerKey: "bailing",
    baseUrl: "https://api.tbox.cn/v1",
    models: [
      {
        id: "Ling-2.5-1T",
        contextWindow: 128000,
        cost: { input: 0.001, output: 0.004 },
      },
    ],
    aliases: ["BaiLing"],
  }),
  openclawPreset(VENDORS.xiaomiMimo, {
    providerKey: "xiaomimimo",
    models: [
      {
        id: "mimo-v2.5-pro",
        reasoning: true,
        input: ["text"],
        contextWindow: 1048576,
        maxTokens: 131072,
        cost: { input: 1, output: 3, cacheRead: 0.2, cacheWrite: 0 },
      },
    ],
    aliases: ["MiMo"],
  }),
  openclawPreset(VENDORS.xiaomiMimoTokenPlanChina, {
    providerKey: "xiaomi-mimo-token-plan",
    models: [
      {
        id: "mimo-v2.5-pro",
        reasoning: true,
        input: ["text"],
        contextWindow: 1048576,
        maxTokens: 131072,
      },
      {
        id: "mimo-v2.5",
        reasoning: true,
        input: ["text", "image"],
        contextWindow: 1048576,
        maxTokens: 131072,
      },
    ],
    aliases: ["MiMo Token Plan (China)", "MiMo Token Plan (China) Multimodal"],
    templateValues: {
      apiKey: {
        label: "Token Plan API Key",
        placeholder: "tp-...",
        editorValue: "",
      },
    },
  }),
  // ========== Aggregators ==========
  openclawPreset(VENDORS.aihubmix, {
    providerKey: "aihubmix",
    ...CLAUDE_OPUS_SONNET,
    apiKeyUrl: "https://aihubmix.com",
    icon: "aihubmix",
    iconColor: "#006FFB",
  }),
  openclawPreset(VENDORS.cherryin, {
    providerKey: "cherryin",
    api: "anthropic-messages",
    models: [
      { id: "anthropic/claude-opus-4.8", contextWindow: 1000000 },
      { id: "anthropic/claude-sonnet-5", contextWindow: 1000000 },
    ],
    fallbacks: ["anthropic/claude-sonnet-5"],
    aliases: ["Opus", "Sonnet"],
  }),
  openclawPreset(VENDORS.dmxapi, {
    providerKey: "dmxapi",
    ...CLAUDE_OPUS_SONNET,
    apiKeyUrl: "https://www.dmxapi.cn",
  }),
  openclawPreset(VENDORS.claudecn, {
    providerKey: "claudecn",
    api: "anthropic-messages",
    models: [
      { id: "claude-opus-4-8", contextWindow: 1000000 },
      { id: "claude-sonnet-5", contextWindow: 1000000 },
      "claude-haiku-4-5",
    ],
    primary: "claude-sonnet-5",
    aliases: ["Opus", "Sonnet", "Haiku"],
  }),
  openclawPreset(VENDORS.runapi, {
    providerKey: "runapi",
    api: "anthropic-messages",
    models: [
      { id: "claude-opus-4-8", contextWindow: 1000000 },
      { id: "claude-sonnet-5", contextWindow: 1000000 },
      "claude-haiku-4-5",
    ],
    primary: "claude-sonnet-5",
    aliases: ["Opus", "Sonnet", "Haiku"],
  }),
  openclawPreset(VENDORS.openrouter, {
    providerKey: "openrouter",
    models: ["anthropic/claude-opus-4.8", "anthropic/claude-sonnet-5"],
    fallbacks: ["anthropic/claude-sonnet-5"],
    aliases: ["Opus", "Sonnet"],
    iconColor: "#6566F1",
    templateValues: apiKeyTemplateValues("sk-or-..."),
  }),
  openclawPreset(VENDORS.therouter, {
    providerKey: "therouter",
    models: [
      {
        id: "anthropic/claude-sonnet-5",
        contextWindow: 1000000,
        cost: { input: 3, output: 15, cacheRead: 0.3, cacheWrite: 3.75 },
      },
      {
        id: "openai/gpt-5.3-codex",
        contextWindow: 400000,
        cost: { input: 5, output: 40, cacheRead: 0.5 },
      },
      {
        id: "openai/gpt-5.2",
        contextWindow: 400000,
        cost: { input: 1.75, output: 14, cacheRead: 0.175 },
      },
      {
        id: "google/gemini-3.5-flash",
        contextWindow: 1000000,
        cost: { input: 1.5, output: 9, cacheRead: 0.15 },
      },
      {
        id: "qwen/qwen3-coder-480b",
        contextWindow: 262144,
        cost: { input: 0.6, output: 2.35 },
      },
    ],
    fallbacks: ["openai/gpt-5.2", "google/gemini-3.5-flash"],
    aliases: {
      "anthropic/claude-sonnet-5": "Sonnet",
      "openai/gpt-5.2": "GPT-5.2",
      "google/gemini-3.5-flash": "Gemini Flash",
      "openai/gpt-5.3-codex": "Codex",
      "qwen/qwen3-coder-480b": "Qwen Coder",
    },
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  openclawPreset(VENDORS.modelscope, {
    providerKey: "modelscope",
    models: [
      {
        id: "ZhipuAI/GLM-5.1",
        contextWindow: 128000,
        cost: { input: 0.001, output: 0.001 },
      },
    ],
    aliases: ["GLM"],
    apiKeyUrl: "https://modelscope.cn/my/myaccesstoken",
    templateValues: baseUrlTemplateValues(
      "https://api-inference.modelscope.cn/v1",
    ),
  }),
  openclawPreset(VENDORS.siliconflow, {
    providerKey: "siliconflow",
    models: [
      {
        id: "Pro/MiniMaxAI/MiniMax-M2.7",
        name: "MiniMax M2.7",
        contextWindow: 200000,
        cost: { input: 0.001, output: 0.004 },
      },
    ],
    aliases: ["MiniMax"],
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  openclawPreset(VENDORS.siliconflowEn, {
    providerKey: "siliconflow-en",
    models: [
      {
        id: "MiniMaxAI/MiniMax-M2.7",
        contextWindow: 200000,
        cost: { input: 0.001, output: 0.004 },
      },
    ],
    aliases: ["MiniMax"],
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  openclawPreset(VENDORS.novitaAi, {
    providerKey: "novita",
    baseUrl: "https://api.novita.ai/openai",
    models: [
      {
        id: "zai-org/glm-5.1",
        name: "GLM-5.1",
        contextWindow: 202800,
        cost: { input: 1, output: 3.2, cacheRead: 0.2 },
      },
    ],
    aliases: ["GLM-5.1"],
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  openclawPreset(VENDORS.nvidia, {
    providerKey: "nvidia",
    models: [
      {
        id: "moonshotai/kimi-k2.5",
        contextWindow: 131072,
        cost: { input: 0.002, output: 0.006 },
      },
    ],
    aliases: ["Kimi"],
    templateValues: apiKeyTemplateValues("nvapi-..."),
  }),
  openclawPreset(VENDORS.pipellm, {
    providerKey: "pipellm",
    api: "anthropic-messages",
    models: [
      {
        id: "claude-opus-4-8",
        name: "claude-opus-4-8",
        contextWindow: 1000000,
        cost: { input: 5, output: 25 },
      },
      {
        id: "claude-sonnet-5",
        name: "claude-sonnet-5",
        contextWindow: 1000000,
        cost: { input: 3, output: 15 },
      },
      {
        id: "claude-haiku-4-5-20251001",
        name: "claude-haiku-4-5-20251001",
        contextWindow: 200000,
        cost: { input: 0.8, output: 4 },
      },
    ],
    fallbacks: ["claude-sonnet-5"],
    aliases: ["Opus", "Sonnet", "Haiku"],
    templateValues: apiKeyTemplateValues("pipe-..."),
  }),
  // ========== Third Party Partners ==========
  openclawPreset(VENDORS.packycode, {
    providerKey: "packycode",
    ...CLAUDE_OPUS_SONNET,
  }),
  openclawPreset(VENDORS.apikeyFun, {
    providerKey: "apikeyfun",
    api: "anthropic-messages",
    models: [
      { id: "claude-opus-4-8", contextWindow: 1000000 },
      { id: "claude-sonnet-5", contextWindow: 1000000 },
      "claude-haiku-4-5",
    ],
    fallbacks: ["claude-sonnet-5"],
    aliases: ["Opus", "Sonnet", "Haiku"],
  }),
  openclawPreset(VENDORS.apinebula, {
    providerKey: "apinebula",
    models: [{ id: "gpt-5.5" }],
  }),
  openclawPreset(VENDORS.atlascloud, {
    providerKey: "atlascloud",
    models: ["zai-org/glm-5.1"],
  }),
  openclawPreset(VENDORS.sudocode, {
    providerKey: "sudocode",
    api: "openai-responses",
    models: ["gpt-5.6-sol"],
  }),
  openclawPreset(VENDORS.cubence, {
    providerKey: "cubence",
    ...CLAUDE_OPUS_SONNET,
  }),
  openclawPreset(VENDORS.aigocode, {
    providerKey: "aigocode",
    ...CLAUDE_OPUS_SONNET,
  }),
  openclawPreset(VENDORS.rightcode, {
    providerKey: "rightcode",
    ...CLAUDE_OPUS_SONNET,
  }),
  openclawPreset(VENDORS.aicodemirror, {
    providerKey: "aicodemirror",
    ...CLAUDE_OPUS_SONNET,
    category: "third_party",
  }),
  openclawPreset(VENDORS.crazyrouter, {
    providerKey: "crazyrouter",
    baseUrl: "https://cn.crazyrouter.com/v1",
    ...CLAUDE_OPUS_SONNET,
    category: "third_party",
  }),
  openclawPreset(VENDORS.sssaicode, {
    providerKey: "sssaicode",
    ...CLAUDE_OPUS_SONNET,
  }),
  openclawPreset(VENDORS.compshare, {
    providerKey: "compshare",
    baseUrl: "https://api.modelverse.cn/v1",
    ...CLAUDE_OPUS,
  }),
  openclawPreset(VENDORS.compshareCodingPlan, {
    providerKey: "compshare-coding",
    baseUrl: "https://cp.compshare.cn/v1",
    ...CLAUDE_OPUS,
  }),
  openclawPreset(VENDORS.micu, { providerKey: "micu", ...CLAUDE_OPUS }),
  openclawPreset(VENDORS.etokAi, { providerKey: "etok", ...CLAUDE_OPUS }),
  buildOpenClawPreset(VENDORS.eFlowcode, {
    settingsConfig: {
      api: "openai-responses",
      apiKey: "",
      baseUrl: "https://e-flowcode.cc/v1",
      headers: {
        "User-Agent":
          "codex_cli_rs/0.77.0 (Windows 10.0.26100; x86_64) WindowsTerminal",
      },
      models: [
        {
          contextWindow: 200000,
          cost: {
            cacheRead: 0,
            cacheWrite: 0,
            input: 0,
            output: 0,
          },
          id: "gpt-5.3-codex",
          maxTokens: 32000,
          name: "gpt-5.3-codex",
        },
        {
          id: "gpt-5.5",
          name: "gpt-5.5",
        },
        {
          id: "gpt-5.2-codex",
          name: "gpt-5.2-codex",
        },
        {
          id: "gpt-5.2",
          name: "gpt-5.2",
        },
      ],
    },
    templateValues: apiKeyTemplateValues("sk-..."),
    suggestedDefaults: {
      model: {
        primary: "eflowcode/gpt-5.3-codex",
        fallbacks: ["eflowcode/gpt-5.5", "eflowcode/gpt-5.2-codex"],
      },
      modelCatalog: {
        "eflowcode/gpt-5.3-codex": { alias: "gpt-5.3-codex" },
        "eflowcode/gpt-5.5": { alias: "gpt-5.5" },
        "eflowcode/gpt-5.2-codex": { alias: "gpt-5.2-codex" },
        "eflowcode/gpt-5.2": { alias: "gpt-5.2" },
      },
    },
  }),
  // ========== Cloud Providers ==========
  buildOpenClawPreset(VENDORS.awsBedrock, {
    settingsConfig: {
      // 请将 us-west-2 替换为你的 AWS Region
      baseUrl: "https://bedrock-runtime.us-west-2.amazonaws.com",
      apiKey: "",
      api: "bedrock-converse-stream",
      models: [
        {
          id: "anthropic.claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25, cacheRead: 0.5, cacheWrite: 6.25 },
        },
        {
          id: "anthropic.claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15, cacheRead: 0.3, cacheWrite: 3.75 },
        },
        {
          id: "anthropic.claude-haiku-4-5-20251022-v1:0",
          name: "Claude Haiku 4.5",
          contextWindow: 200000,
          cost: { input: 0.8, output: 4, cacheRead: 0.08, cacheWrite: 1 },
        },
      ],
    },
  }),
];
