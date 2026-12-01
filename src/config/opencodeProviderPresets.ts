import type { ProviderCategory, OpenCodeProviderConfig } from "../types";
import type { PresetTheme, TemplateValueConfig } from "./claudeProviderPresets";
import { vendorMeta } from "./vendors/registry";
import { apiKeyTemplate } from "./presetTemplates";
import {
  openclawProviderPresets,
  type OpenClawProviderPreset,
} from "./openclawProviderPresets";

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

/** Per-preset differences from the OpenClaw projection (REF-18). */
export interface OpenCodeOverride {
  /** AI SDK package when it does not follow from the OpenClaw `api` */
  npm?: string;
  /** `options.baseURL` when it differs from the OpenClaw `baseUrl` */
  baseURL?: string;
  /** `false`: no `options.setCacheKey` */
  setCacheKey?: false;
  /** `false`: no `settingsConfig.name` */
  name?: false;
}

const OPENCLAW_API_TO_NPM: Record<string, string> = {
  "anthropic-messages": "@ai-sdk/anthropic",
  "openai-completions": "@ai-sdk/openai-compatible",
  "openai-responses": "@ai-sdk/openai",
};

/**
 * OpenClaw preset → OpenCode preset (REF-18). OpenCode and OpenClaw describe the
 * same vendor endpoint and model list in two config shapes, so the OpenCode
 * entry is derived: the AI SDK package follows from the OpenClaw `api`, the
 * models become `{ id: { name } }`, and the `baseUrl` template value is renamed
 * to `baseURL`. Template values are copied, so each preset keeps its own
 * mutable `editorValue`.
 */
export function toOpenCodePreset(
  preset: OpenClawProviderPreset,
  override: OpenCodeOverride = {},
): OpenCodeProviderPreset {
  const {
    settingsConfig: claw,
    suggestedDefaults: _defaults,
    templateValues,
    ...meta
  } = preset;
  const options: Record<string, unknown> = {
    baseURL: override.baseURL ?? claw.baseUrl,
    apiKey: "",
  };
  if (override.setCacheKey !== false) options.setCacheKey = true;
  const settingsConfig = {
    npm: override.npm ?? OPENCLAW_API_TO_NPM[claw.api ?? ""],
    ...(override.name === false ? {} : { name: preset.name }),
    options,
    models: Object.fromEntries(
      (claw.models ?? []).map((m) => [m.id, { name: m.name }]),
    ),
  } as OpenCodeProviderConfig;
  const projected: OpenCodeProviderPreset = { ...meta, settingsConfig };
  if (templateValues) {
    const { baseUrl, ...rest } = JSON.parse(
      JSON.stringify(templateValues),
    ) as Record<string, TemplateValueConfig>;
    projected.templateValues = baseUrl ? { baseURL: baseUrl, ...rest } : rest;
  }
  return projected;
}

const openclawPresetByName = new Map(
  openclawProviderPresets.map((preset) => [preset.name, preset]),
);

/**
 * OpenCode preset list (order = UI order). A name (optionally with an override)
 * is projected from the OpenClaw preset of that name; a full object is an
 * OpenCode-only preset or one whose model list genuinely differs.
 */
const OPENCODE_PRESETS: (
  | string
  | [string, OpenCodeOverride]
  | OpenCodeProviderPreset
)[] = [
  ["Shengsuanyun", { baseURL: "https://router.shengsuanyun.com/api/v1" }],
  "Qiniu",
  "FennoAI",
  "ZetaAPI",
  "TeamoRouter",
  "Amux",
  "Code0",
  "NekoCode",
  "火山Agentplan",
  "BytePlus",
  {
    name: "DouBaoSeed",
    ...vendorMeta("DouBaoSeed"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "DouBaoSeed",
      options: {
        baseURL: "https://ark.cn-beijing.volces.com/api/v3",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "doubao-seed-2-1-pro-260628": {
          name: "Doubao Seed 2.1 Pro",
        },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  "CCSub",
  "SubRouter",
  "Unity2.ai",
  ["DeepSeek", { name: false }],
  "Zhipu GLM",
  "Zhipu GLM en",
  {
    name: "Bailian",
    ...vendorMeta("Bailian"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "Bailian",
      options: {
        baseURL: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {},
    },
    templateValues: {
      baseURL: {
        label: "Base URL",
        placeholder: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        defaultValue: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        editorValue: "",
      },
      apiKey: {
        label: "API Key",
        placeholder: "sk-...",
        editorValue: "",
      },
    },
  },
  "Kimi",
  ["Kimi For Coding", { npm: "@ai-sdk/anthropic" }],
  "StepFun",
  ["StepFun en", { setCacheKey: false }],
  {
    name: "StepFun Step Plan",
    websiteUrl: "https://platform.stepfun.com/docs/zh/step-plan/overview",
    apiKeyUrl: "https://platform.stepfun.com/interface-key",
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "StepFun Step Plan",
      options: {
        baseURL: "https://api.stepfun.com/step_plan/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "step-3.5-flash": { name: "Step 3.5 Flash" },
      },
    },
    category: "cn_official",
    icon: "stepfun",
    iconColor: "#005AFF",
    templateValues: apiKeyTemplate("step-..."),
  },
  "ModelScope",
  {
    name: "KAT-Coder",
    ...vendorMeta("KAT-Coder"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "KAT-Coder",
      options: {
        baseURL:
          "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "KAT-Coder-Pro": { name: "KAT-Coder Pro" },
      },
    },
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
      apiKey: {
        label: "API Key",
        placeholder: "",
        editorValue: "",
      },
    },
  },
  {
    name: "Longcat",
    ...vendorMeta("Longcat"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "Longcat",
      options: {
        baseURL: "https://api.longcat.chat/openai/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "LongCat-2.0": {
          name: "LongCat 2.0",
          options: { thinking: { type: "disabled" } },
        },
      },
    },
    templateValues: {
      baseURL: {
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
  },
  "MiniMax",
  "MiniMax en",
  {
    name: "BaiLing",
    ...vendorMeta("BaiLing"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "BaiLing",
      options: {
        baseURL: "https://api.tbox.cn/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "Ling-2.5-1T": { name: "Ling 2.5-1T" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  {
    name: "Xiaomi MiMo",
    ...vendorMeta("Xiaomi MiMo"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "Xiaomi MiMo",
      options: {
        baseURL: "https://api.xiaomimimo.com/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "mimo-v2.5-pro": {
          name: "MiMo V2.5 Pro",
          limit: { context: 1048576, output: 131072 },
          modalities: { input: ["text"], output: ["text"] },
        },
        "mimo-v2.5": {
          name: "MiMo V2.5",
          limit: { context: 1048576, output: 131072 },
          modalities: { input: ["text", "image"], output: ["text"] },
        },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  {
    name: "Xiaomi MiMo Token Plan (China)",
    ...vendorMeta("Xiaomi MiMo Token Plan (China)"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "Xiaomi MiMo Token Plan (China)",
      options: {
        baseURL: "https://token-plan-cn.xiaomimimo.com/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "mimo-v2.5-pro": {
          name: "MiMo V2.5 Pro",
          limit: { context: 1048576, output: 131072 },
          modalities: { input: ["text"], output: ["text"] },
        },
        "mimo-v2.5": {
          name: "MiMo V2.5",
          limit: { context: 1048576, output: 131072 },
          modalities: { input: ["text", "image"], output: ["text"] },
        },
      },
    },
    templateValues: apiKeyTemplate("tp-...", "Token Plan API Key"),
  },
  {
    name: "OpenCode Go",
    ...vendorMeta("OpenCode Go"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "OpenCode Go",
      options: {
        baseURL: "https://opencode.ai/zen/go/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "glm-5.2": { name: "GLM 5.2" },
        "kimi-k2.7-code": { name: "Kimi K2.7 Code" },
        "deepseek-v4-pro": { name: "DeepSeek V4 Pro" },
        "deepseek-v4-flash": { name: "DeepSeek V4 Flash" },
        "mimo-v2.5-pro": { name: "MiMo V2.5 Pro" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  ["AiHubMix", { baseURL: "https://aihubmix.com/v1" }],
  ["CherryIN", { baseURL: "https://open.cherryin.net/v1" }],
  ["DMXAPI", { baseURL: "https://www.dmxapi.cn/v1" }],
  ["OpenRouter", { npm: "@ai-sdk/anthropic" }],
  "TheRouter",
  {
    name: "Novita AI",
    ...vendorMeta("Novita AI"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "Novita AI",
      options: {
        baseURL: "https://api.novita.ai/openai",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "zai-org/glm-5.1": { name: "GLM-5.1" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  {
    name: "Nvidia",
    ...vendorMeta("Nvidia"),
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "Nvidia",
      options: {
        baseURL: "https://integrate.api.nvidia.com/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "moonshotai/kimi-k2.5": { name: "Kimi K2.5" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  "PIPELLM",
  ["PackyCode", { baseURL: "https://www.packyapi.com/v1" }],
  ["APIKEY.FUN", { baseURL: "https://api.apikey.fun/v1" }],
  "APINebula",
  "AtlasCloud",
  "SudoCode",
  ["Cubence", { baseURL: "https://api.cubence.com/v1" }],
  "AIGoCode",
  {
    name: "RightCode",
    ...vendorMeta("RightCode"),
    settingsConfig: {
      npm: "@ai-sdk/openai",
      name: "RightCode",
      options: {
        baseURL: "https://right.codes/codex/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "gpt-5.5": { name: "GPT-5.5" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  {
    name: "AICodeMirror",
    ...vendorMeta("AICodeMirror"),
    settingsConfig: {
      npm: "@ai-sdk/anthropic",
      name: "AICodeMirror",
      options: {
        baseURL: "https://api.aicodemirror.com/api/claudecode",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4.8": { name: "Claude Opus 4.8" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  "ClaudeCN",
  "RunAPI",
  ["CrazyRouter", { baseURL: "https://cn.crazyrouter.com" }],
  ["SSSAiCode", { baseURL: "https://node-hk.sssaicodeapi.com/api/v1" }],
  {
    name: "Micu",
    ...vendorMeta("Micu"),
    settingsConfig: {
      npm: "@ai-sdk/anthropic",
      name: "Micu",
      options: {
        baseURL: "https://www.micuapi.ai/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  {
    name: "ETok.ai",
    ...vendorMeta("ETok.ai"),
    settingsConfig: {
      npm: "@ai-sdk/anthropic",
      name: "ETok",
      options: {
        baseURL: "https://api.etok.ai/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
      },
    },
    templateValues: apiKeyTemplate(),
  },
  {
    name: "E-FlowCode",
    ...vendorMeta("E-FlowCode"),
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
    templateValues: apiKeyTemplate("sk-..."),
  },
  {
    name: "AWS Bedrock",
    ...vendorMeta("AWS Bedrock"),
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
  },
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

export const opencodeProviderPresets: OpenCodeProviderPreset[] =
  OPENCODE_PRESETS.map((entry) => {
    if (typeof entry === "object" && !Array.isArray(entry)) return entry;
    const [name, override] = typeof entry === "string" ? [entry] : entry;
    const preset = openclawPresetByName.get(name);
    if (!preset) {
      throw new Error(`OpenCode preset "${name}" has no OpenClaw preset`);
    }
    return toOpenCodePreset(preset, override);
  });
