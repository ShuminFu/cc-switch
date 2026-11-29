import type {
  ProviderCategory,
  OpenCodeModel,
  OpenCodeProviderConfig,
} from "../types";
import type { PresetTheme, TemplateValueConfig } from "./claudeProviderPresets";
import {
  apiKeyTemplateValues,
  baseUrlTemplateValues,
  buildOpenCodePreset,
  VENDORS,
  type AppPresetFields,
  vendorBaseUrl,
  type VendorMeta,
} from "./vendors";
import { resolvePresetModel, type PresetModelRef } from "./presetModels";

export interface OpenCodeProviderPreset {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  apiKeyUrl?: string;
  settingsConfig: OpenCodeProviderConfig;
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
}

export const opencodeNpmPackages = [
  { value: "@ai-sdk/openai", label: "OpenAI Responses" },
  { value: "@ai-sdk/openai-compatible", label: "OpenAI Compatible" },
  { value: "@ai-sdk/anthropic", label: "Anthropic" },
  { value: "@ai-sdk/amazon-bedrock", label: "Amazon Bedrock" },
  { value: "@ai-sdk/google", label: "Google (Gemini)" },
] as const;

export interface PresetModelVariant {
  id: string;
  name?: string;
  contextLimit?: number;
  outputLimit?: number;
  modalities?: { input: string[]; output: string[] };
  options?: Record<string, unknown>;
  variants?: Record<string, Record<string, unknown>>;
}

export const OPENCODE_PRESET_MODEL_VARIANTS: Record<
  string,
  PresetModelVariant[]
> = {
  "@ai-sdk/openai-compatible": [
    {
      id: "MiniMax-M2.7",
      name: "MiniMax M2.7",
      contextLimit: 204800,
      outputLimit: 131072,
      modalities: { input: ["text"], output: ["text"] },
    },
    {
      id: "glm-5.1",
      name: "GLM 5.1",
      contextLimit: 204800,
      outputLimit: 131072,
      modalities: { input: ["text"], output: ["text"] },
    },
    {
      id: "kimi-k2.6",
      name: "Kimi K2.6",
      contextLimit: 262144,
      outputLimit: 262144,
      modalities: { input: ["text", "image", "video"], output: ["text"] },
    },
    {
      id: "step-3.5-flash-2603",
      name: "Step 3.5 Flash 2603",
      contextLimit: 262144,
    },
    {
      id: "step-3.5-flash",
      name: "Step 3.5 Flash",
      contextLimit: 262144,
    },
  ],
  "@ai-sdk/google": [
    {
      id: "gemini-2.5-flash-lite",
      name: "Gemini 2.5 Flash Lite",
      contextLimit: 1048576,
      outputLimit: 65536,
      modalities: {
        input: ["text", "image", "pdf", "video", "audio"],
        output: ["text"],
      },
      variants: {
        auto: {
          thinkingConfig: { includeThoughts: true, thinkingBudget: -1 },
        },
        "no-thinking": { thinkingConfig: { thinkingBudget: 0 } },
      },
    },
    {
      id: "gemini-3.5-flash",
      name: "Gemini 3.5 Flash",
      contextLimit: 1048576,
      outputLimit: 65536,
      modalities: {
        input: ["text", "image", "pdf", "video", "audio"],
        output: ["text"],
      },
      variants: {
        minimal: {
          thinkingConfig: { includeThoughts: true, thinkingLevel: "minimal" },
        },
        low: {
          thinkingConfig: { includeThoughts: true, thinkingLevel: "low" },
        },
        medium: {
          thinkingConfig: { includeThoughts: true, thinkingLevel: "medium" },
        },
        high: {
          thinkingConfig: { includeThoughts: true, thinkingLevel: "high" },
        },
      },
    },
  ],
  "@ai-sdk/openai": [
    {
      id: "gpt-5.5",
      name: "GPT-5.5",
      contextLimit: 400000,
      outputLimit: 128000,
      modalities: { input: ["text", "image"], output: ["text"] },
      variants: {
        low: {
          reasoningEffort: "low",
          reasoningSummary: "auto",
          textVerbosity: "medium",
        },
        medium: {
          reasoningEffort: "medium",
          reasoningSummary: "auto",
          textVerbosity: "medium",
        },
        high: {
          reasoningEffort: "high",
          reasoningSummary: "auto",
          textVerbosity: "medium",
        },
        xhigh: {
          reasoningEffort: "xhigh",
          reasoningSummary: "auto",
          textVerbosity: "medium",
        },
      },
    },
  ],
  "@ai-sdk/amazon-bedrock": [
    {
      id: "global.anthropic.claude-opus-4-8",
      name: "Claude Opus 4.8",
      contextLimit: 1000000,
      outputLimit: 128000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
    },
    {
      id: "global.anthropic.claude-sonnet-5",
      name: "Claude Sonnet 5",
      contextLimit: 1000000,
      outputLimit: 64000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
    },
    {
      id: "global.anthropic.claude-haiku-4-5-20251001-v1:0",
      name: "Claude Haiku 4.5",
      contextLimit: 200000,
      outputLimit: 64000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
    },
    {
      id: "us.amazon.nova-pro-v1:0",
      name: "Amazon Nova Pro",
      contextLimit: 300000,
      outputLimit: 5000,
      modalities: { input: ["text", "image"], output: ["text"] },
    },
    {
      id: "us.meta.llama4-maverick-17b-instruct-v1:0",
      name: "Meta Llama 4 Maverick",
      contextLimit: 131072,
      outputLimit: 131072,
      modalities: { input: ["text"], output: ["text"] },
    },
    {
      id: "us.deepseek.r1-v1:0",
      name: "DeepSeek R1",
      contextLimit: 131072,
      outputLimit: 131072,
      modalities: { input: ["text"], output: ["text"] },
    },
  ],
  "@ai-sdk/anthropic": [
    {
      id: "claude-sonnet-4-5-20250929",
      name: "Claude Sonnet 4.5",
      contextLimit: 200000,
      outputLimit: 64000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
      variants: {
        low: { effort: "low" },
        medium: { effort: "medium" },
        high: { effort: "high" },
      },
    },
    {
      id: "claude-opus-4-5-20251101",
      name: "Claude Opus 4.5",
      contextLimit: 200000,
      outputLimit: 64000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
      variants: {
        low: { thinking: { budgetTokens: 5000, type: "enabled" } },
        medium: { thinking: { budgetTokens: 13000, type: "enabled" } },
        high: { thinking: { budgetTokens: 18000, type: "enabled" } },
      },
    },
    {
      id: "claude-opus-4-8",
      name: "Claude Opus 4.8",
      contextLimit: 1000000,
      outputLimit: 128000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
      variants: {
        low: { effort: "low" },
        medium: { effort: "medium" },
        high: { effort: "high" },
        max: { effort: "max" },
      },
    },
    {
      id: "claude-haiku-4-5-20251001",
      name: "Claude Haiku 4.5",
      contextLimit: 200000,
      outputLimit: 64000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
    },
    {
      id: "gemini-claude-opus-4-5-thinking",
      name: "Antigravity - Claude Opus 4.5",
      contextLimit: 200000,
      outputLimit: 64000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
      variants: {
        low: { effort: "low" },
        medium: { effort: "medium" },
        high: { effort: "high" },
      },
    },
    {
      id: "gemini-claude-sonnet-4-5-thinking",
      name: "Antigravity - Claude Sonnet 4.5",
      contextLimit: 200000,
      outputLimit: 64000,
      modalities: { input: ["text", "image", "pdf"], output: ["text"] },
      variants: {
        low: { thinking: { budgetTokens: 5000, type: "enabled" } },
        medium: { thinking: { budgetTokens: 13000, type: "enabled" } },
        high: { thinking: { budgetTokens: 18000, type: "enabled" } },
      },
    },
  ],
};

/**
 * Look up preset metadata for a model by npm package and model ID.
 * Returns enrichment fields (options, limit, modalities) that can be
 * merged into a model definition when the user's config doesn't already
 * provide them.
 */
export function getPresetModelDefaults(
  npm: string,
  modelId: string,
): PresetModelVariant | undefined {
  const models = OPENCODE_PRESET_MODEL_VARIANTS[npm];
  if (!models) return undefined;
  return models.find((m) => m.id === modelId);
}

/** Fields of an OpenCode preset template (CCS-212). */
type OpenCodePresetOptions = Omit<
  AppPresetFields<OpenCodeProviderPreset>,
  "settingsConfig"
> & {
  /** Defaults to the vendor's `/v1` endpoint. */
  baseUrl?: string;
  models: PresetModelRef<OpenCodeModel & { id: string }>[];
  /** AI SDK package; defaults to `@ai-sdk/openai-compatible`. */
  npm?: string;
  /** Provider display name; defaults to the preset name. */
  providerName?: string;
  /** Defaults to true. */
  setCacheKey?: boolean;
};

/**
 * OpenCode provider at `baseUrl` with an empty API key and the API key
 * template value; models (keyed by id) are resolved from the shared model
 * table.
 */
function opencodePreset(
  vendor: VendorMeta,
  {
    baseUrl,
    models,
    npm = "@ai-sdk/openai-compatible",
    providerName,
    setCacheKey = true,
    ...fields
  }: OpenCodePresetOptions,
): OpenCodeProviderPreset {
  return buildOpenCodePreset(vendor, {
    templateValues: apiKeyTemplateValues(),
    ...fields,
    settingsConfig: {
      npm,
      name: providerName ?? fields.name ?? vendor.name,
      options: {
        baseURL: baseUrl ?? vendorBaseUrl(vendor, true),
        apiKey: "",
        ...(setCacheKey && { setCacheKey }),
      },
      models: Object.fromEntries(
        models.map((ref) => {
          const { id, ...model } = resolvePresetModel<
            OpenCodeModel & { id: string }
          >(ref);
          return [id, model];
        }),
      ),
    },
  });
}

/** Claude Sonnet / Opus through the Anthropic AI SDK package. */
const CLAUDE_SONNET_OPUS = {
  npm: "@ai-sdk/anthropic",
  models: ["claude-sonnet-5", "claude-opus-4-8"],
} satisfies Partial<OpenCodePresetOptions>;

export const opencodeProviderPresets: OpenCodeProviderPreset[] = [
  opencodePreset(VENDORS.shengsuanyun, {
    npm: "@ai-sdk/anthropic",
    models: ["anthropic/claude-opus-4.8", "anthropic/claude-sonnet-5"],
  }),
  opencodePreset(VENDORS.qiniu, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.fennoai, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.zetaapi, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.teamorouter, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.amux, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.code0, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.nekocode, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.huoshan, {
    baseUrl: "https://ark.cn-beijing.volces.com/api/coding/v3",
    models: ["ark-code-latest"],
  }),
  opencodePreset(VENDORS.byteplus, {
    baseUrl: "https://ark.ap-southeast.bytepluses.com/api/coding/v3",
    models: ["ark-code-latest"],
  }),
  opencodePreset(VENDORS.doubaoseed, {
    baseUrl: "https://ark.cn-beijing.volces.com/api/v3",
    models: ["doubao-seed-2-1-pro-260628"],
  }),
  opencodePreset(VENDORS.ccsub, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.subrouter, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.unity2Ai, { models: ["gpt-5.5"] }),
  buildOpenCodePreset(VENDORS.deepseek, {
    apiKeyUrl: "https://platform.deepseek.com/api_keys",
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      options: {
        baseURL: "https://api.deepseek.com/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "deepseek-v4-pro": { name: "DeepSeek V4 Pro" },
        "deepseek-v4-flash": { name: "DeepSeek V4 Flash" },
      },
    },
    iconColor: "#1E88E5",
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  opencodePreset(VENDORS.zhipuGlm, {
    baseUrl: "https://open.bigmodel.cn/api/coding/paas/v4",
    models: ["glm-5.1"],
    templateValues: baseUrlTemplateValues(
      "https://open.bigmodel.cn/api/coding/paas/v4",
      "",
      "baseURL",
    ),
  }),
  opencodePreset(VENDORS.zhipuGlmEn, {
    baseUrl: "https://api.z.ai/api/coding/paas/v4",
    models: ["glm-5.1"],
    templateValues: baseUrlTemplateValues(
      "https://api.z.ai/api/coding/paas/v4",
      "",
      "baseURL",
    ),
  }),
  opencodePreset(VENDORS.bailian, {
    models: [],
    apiKeyUrl: "https://bailian.console.aliyun.com/#/api-key",
    templateValues: baseUrlTemplateValues(
      "https://dashscope.aliyuncs.com/compatible-mode/v1",
      "sk-...",
      "baseURL",
    ),
  }),
  opencodePreset(VENDORS.kimi, {
    models: ["kimi-k2.7-code"],
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    templateValues: baseUrlTemplateValues(
      "https://api.moonshot.cn/v1",
      "sk-...",
      "baseURL",
    ),
  }),
  opencodePreset(VENDORS.kimiForCoding, {
    baseUrl: "https://api.kimi.com/coding/v1",
    npm: "@ai-sdk/anthropic",
    models: ["kimi-for-coding"],
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    templateValues: baseUrlTemplateValues(
      "https://api.kimi.com/coding/v1",
      "sk-...",
      "baseURL",
    ),
  }),
  opencodePreset(
    {
      name: "StepFun",
      websiteUrl: "https://platform.stepfun.com/step-plan",
      apiKeyUrl: "https://platform.stepfun.com/interface-key",
      category: "cn_official",
      icon: "stepfun",
      iconColor: "#16D6D2",
    },
    {
      baseUrl: "https://api.stepfun.com/step_plan/v1",
      models: ["step-3.5-flash-2603", "step-3.5-flash"],
      templateValues: baseUrlTemplateValues(
        "https://api.stepfun.com/step_plan/v1",
        "step-...",
        "baseURL",
      ),
    },
  ),
  opencodePreset(VENDORS.stepfunEn, {
    setCacheKey: false,
    models: ["step-3.5-flash-2603", "step-3.5-flash"],
    templateValues: baseUrlTemplateValues(
      "https://api.stepfun.ai/step_plan/v1",
      "step-...",
      "baseURL",
    ),
  }),
  opencodePreset(
    {
      name: "StepFun Step Plan",
      websiteUrl: "https://platform.stepfun.com/docs/zh/step-plan/overview",
      apiKeyUrl: "https://platform.stepfun.com/interface-key",
      category: "cn_official",
      icon: "stepfun",
      iconColor: "#005AFF",
    },
    {
      baseUrl: "https://api.stepfun.com/step_plan/v1",
      models: ["step-3.5-flash"],
      templateValues: apiKeyTemplateValues("step-..."),
    },
  ),
  opencodePreset(VENDORS.modelscope, {
    models: ["ZhipuAI/GLM-5.1"],
    apiKeyUrl: "https://modelscope.cn/my/myaccesstoken",
    templateValues: baseUrlTemplateValues(
      "https://api-inference.modelscope.cn/v1",
      "",
      "baseURL",
    ),
  }),
  opencodePreset(VENDORS.katCoder, {
    baseUrl:
      "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
    models: ["KAT-Coder-Pro"],
    templateValues: {
      baseURL: {
        label: "Base URL",
        placeholder:
          "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
        defaultValue:
          "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
        editorValue: "",
      },
      ENDPOINT_ID: {
        label: "Vanchin Endpoint ID",
        placeholder: "ep-xxx-xxx",
        defaultValue: "",
        editorValue: "",
      },
      apiKey: { label: "API Key", placeholder: "", editorValue: "" },
    },
  }),
  opencodePreset(VENDORS.longcat, {
    models: [
      { id: "LongCat-2.0", options: { thinking: { type: "disabled" } } },
    ],
    templateValues: baseUrlTemplateValues(
      "https://api.longcat.chat/openai/v1",
      "",
      "baseURL",
    ),
  }),
  opencodePreset(VENDORS.minimax, { models: ["MiniMax-M2.7"] }),
  opencodePreset(VENDORS.minimaxEn, { models: ["MiniMax-M2.7"] }),
  opencodePreset(VENDORS.bailing, {
    baseUrl: "https://api.tbox.cn/v1",
    models: [{ id: "Ling-2.5-1T", name: "Ling 2.5-1T" }],
  }),
  opencodePreset(VENDORS.xiaomiMimo, {
    models: [
      {
        id: "mimo-v2.5-pro",
        limit: { context: 1048576, output: 131072 },
        modalities: { input: ["text"], output: ["text"] },
      },
      {
        id: "mimo-v2.5",
        limit: { context: 1048576, output: 131072 },
        modalities: { input: ["text", "image"], output: ["text"] },
      },
    ],
  }),
  opencodePreset(VENDORS.xiaomiMimoTokenPlanChina, {
    models: [
      {
        id: "mimo-v2.5-pro",
        limit: { context: 1048576, output: 131072 },
        modalities: { input: ["text"], output: ["text"] },
      },
      {
        id: "mimo-v2.5",
        limit: { context: 1048576, output: 131072 },
        modalities: { input: ["text", "image"], output: ["text"] },
      },
    ],
    templateValues: {
      apiKey: {
        label: "Token Plan API Key",
        placeholder: "tp-...",
        editorValue: "",
      },
    },
  }),
  opencodePreset(VENDORS.opencodeGo, {
    models: [
      { id: "glm-5.2", name: "GLM 5.2" },
      "kimi-k2.7-code",
      "deepseek-v4-pro",
      "deepseek-v4-flash",
      "mimo-v2.5-pro",
    ],
  }),
  opencodePreset(VENDORS.aihubmix, {
    ...CLAUDE_SONNET_OPUS,
    apiKeyUrl: "https://aihubmix.com",
    icon: "aihubmix",
    iconColor: "#006FFB",
  }),
  opencodePreset(VENDORS.cherryin, {
    npm: "@ai-sdk/anthropic",
    models: ["anthropic/claude-sonnet-5", "anthropic/claude-opus-4.8"],
  }),
  opencodePreset(VENDORS.dmxapi, {
    ...CLAUDE_SONNET_OPUS,
    apiKeyUrl: "https://www.dmxapi.cn",
  }),
  opencodePreset(VENDORS.openrouter, {
    npm: "@ai-sdk/anthropic",
    models: ["anthropic/claude-sonnet-5", "anthropic/claude-opus-4.8"],
    iconColor: "#6566F1",
    templateValues: apiKeyTemplateValues("sk-or-..."),
  }),
  opencodePreset(VENDORS.therouter, {
    models: [
      "anthropic/claude-sonnet-5",
      "openai/gpt-5.3-codex",
      "openai/gpt-5.2",
      "google/gemini-3.5-flash",
      "qwen/qwen3-coder-480b",
    ],
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  opencodePreset(VENDORS.novitaAi, {
    baseUrl: "https://api.novita.ai/openai",
    models: [{ id: "zai-org/glm-5.1", name: "GLM-5.1" }],
  }),
  opencodePreset(VENDORS.nvidia, { models: ["moonshotai/kimi-k2.5"] }),
  opencodePreset(VENDORS.pipellm, {
    baseUrl: "https://cc-api.pipellm.ai",
    npm: "@ai-sdk/anthropic",
    models: [
      { id: "claude-opus-4-8", name: "claude-opus-4-8" },
      { id: "claude-sonnet-5", name: "claude-sonnet-5" },
      { id: "claude-haiku-4-5-20251001", name: "claude-haiku-4-5-20251001" },
    ],
    templateValues: apiKeyTemplateValues("pipe-..."),
  }),
  opencodePreset(VENDORS.packycode, { ...CLAUDE_SONNET_OPUS }),
  opencodePreset(VENDORS.apikeyFun, {
    npm: "@ai-sdk/anthropic",
    models: ["claude-opus-4-8", "claude-sonnet-5", "claude-haiku-4-5"],
  }),
  opencodePreset(VENDORS.apinebula, { models: ["gpt-5.5"] }),
  opencodePreset(VENDORS.atlascloud, { models: ["zai-org/glm-5.1"] }),
  opencodePreset(VENDORS.sudocode, {
    npm: "@ai-sdk/openai",
    models: ["gpt-5.6-sol"],
  }),
  opencodePreset(VENDORS.cubence, { ...CLAUDE_SONNET_OPUS }),
  opencodePreset(VENDORS.aigocode, {
    baseUrl: "https://api.aigocode.com",
    ...CLAUDE_SONNET_OPUS,
  }),
  opencodePreset(VENDORS.rightcode, {
    baseUrl: "https://right.codes/codex/v1",
    npm: "@ai-sdk/openai",
    models: ["gpt-5.5"],
  }),
  opencodePreset(VENDORS.aicodemirror, {
    baseUrl: "https://api.aicodemirror.com/api/claudecode",
    npm: "@ai-sdk/anthropic",
    models: [
      "claude-sonnet-5",
      { id: "claude-opus-4.8", name: "Claude Opus 4.8" },
    ],
    category: "third_party",
  }),
  opencodePreset(VENDORS.claudecn, {
    baseUrl: "https://claudecn.top",
    npm: "@ai-sdk/anthropic",
    models: ["claude-sonnet-5", "claude-opus-4-8", "claude-haiku-4-5"],
  }),
  opencodePreset(VENDORS.runapi, {
    baseUrl: "https://runapi.co",
    npm: "@ai-sdk/anthropic",
    models: ["claude-sonnet-5", "claude-opus-4-8", "claude-haiku-4-5"],
  }),
  opencodePreset(VENDORS.crazyrouter, {
    baseUrl: "https://cn.crazyrouter.com",
    ...CLAUDE_SONNET_OPUS,
    category: "third_party",
  }),
  opencodePreset(VENDORS.sssaicode, { ...CLAUDE_SONNET_OPUS }),
  opencodePreset(VENDORS.micu, {
    npm: "@ai-sdk/anthropic",
    models: ["claude-opus-4-8", "claude-sonnet-5"],
  }),
  opencodePreset(VENDORS.etokAi, {
    npm: "@ai-sdk/anthropic",
    providerName: "ETok",
    models: ["claude-opus-4-8", "claude-sonnet-5"],
  }),
  buildOpenCodePreset(VENDORS.eFlowcode, {
    settingsConfig: {
      npm: "@ai-sdk/openai",
      options: {
        apiKey: "",
        baseURL: "https://e-flowcode.cc/v1",
      },
      models: {
        "gpt-5.2-codex": {
          name: "gpt-5.2-codex",
        },
        "gpt-5.3-codex": {
          name: "gpt-5.3-codex",
        },
      },
    },
    templateValues: apiKeyTemplateValues("sk-..."),
  }),
  buildOpenCodePreset(VENDORS.awsBedrock, {
    settingsConfig: {
      npm: "@ai-sdk/amazon-bedrock",
      name: "AWS Bedrock",
      options: {
        region: "${region}",
        accessKeyId: "${accessKeyId}",
        secretAccessKey: "${secretAccessKey}",
        setCacheKey: true,
      },
      models: {
        "global.anthropic.claude-opus-4-8": { name: "Claude Opus 4.8" },
        "global.anthropic.claude-sonnet-5": {
          name: "Claude Sonnet 5",
        },
        "global.anthropic.claude-haiku-4-5-20251001-v1:0": {
          name: "Claude Haiku 4.5",
        },
        "us.amazon.nova-pro-v1:0": { name: "Amazon Nova Pro" },
        "us.meta.llama4-maverick-17b-instruct-v1:0": {
          name: "Meta Llama 4 Maverick",
        },
        "us.deepseek.r1-v1:0": { name: "DeepSeek R1" },
      },
    },
    templateValues: {
      region: {
        label: "AWS Region",
        placeholder: "us-west-2",
        defaultValue: "us-west-2",
        editorValue: "us-west-2",
      },
      accessKeyId: {
        label: "Access Key ID",
        placeholder: "AKIA...",
        editorValue: "",
      },
      secretAccessKey: {
        label: "Secret Access Key",
        placeholder: "your-secret-key",
        editorValue: "",
      },
    },
  }),
  {
    name: "Oh My OpenCode",
    websiteUrl: "https://github.com/code-yeongyu/oh-my-openagent",
    settingsConfig: {
      npm: "",
      options: {},
      models: {},
    },
    category: "omo" as ProviderCategory,
    icon: "opencode",
    iconColor: "#8B5CF6",
    isCustomTemplate: true,
  },
  {
    name: "Oh My OpenCode Slim",
    websiteUrl: "https://github.com/alvinunreal/oh-my-opencode-slim",
    settingsConfig: {
      npm: "",
      options: {},
      models: {},
    },
    category: "omo-slim" as ProviderCategory,
    icon: "opencode",
    iconColor: "#6366F1",
    isCustomTemplate: true,
  },
];
