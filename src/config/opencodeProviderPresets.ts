import type { OpenCodeProviderConfig } from "../types";
import type { TemplateValueConfig } from "./claudeProviderPresets";
import {
  apiKeyTemplate,
  baseUrlTemplate,
  resolvePresets,
  type PresetSpec,
  type VendorPresetBase,
} from "./presets/resolve";

/** Vendor metadata (name, URLs, partner flags, icon, ...) comes from VendorPresetBase. */
export interface OpenCodeProviderPreset extends VendorPresetBase {
  settingsConfig: OpenCodeProviderConfig;
  templateValues?: Record<string, TemplateValueConfig>;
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

/** `settingsConfig` for an AI SDK provider reached through `baseURL`. */
function opencodeSettings(
  name: string,
  baseURL: string,
  models: OpenCodeProviderConfig["models"],
  npm = "@ai-sdk/openai-compatible",
): OpenCodeProviderConfig {
  return {
    npm,
    name,
    options: { baseURL, apiKey: "", setCacheKey: true },
    models,
  };
}

const opencodeProviderPresetsSpecs: PresetSpec<OpenCodeProviderPreset>[] = [
  {
    vendorId: "shengsuanyun",
    settingsConfig: opencodeSettings(
      "Shengsuanyun",
      "https://router.shengsuanyun.com/api/v1",
      {
        "anthropic/claude-opus-4.8": { name: "Claude Opus 4.8" },
        "anthropic/claude-sonnet-5": { name: "Claude Sonnet 5" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "qiniu",
    settingsConfig: opencodeSettings("Qiniu", "https://api.qnaigc.com/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "fennoai",
    settingsConfig: opencodeSettings("FennoAI", "https://api.fenno.ai/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "zetaapi",
    settingsConfig: opencodeSettings("ZetaAPI", "https://api.zetaapi.ai/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "teamorouter",
    settingsConfig: opencodeSettings(
      "TeamoRouter",
      "https://api.teamorouter.com/v1",
      { "gpt-5.5": { name: "GPT-5.5" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "amux",
    settingsConfig: opencodeSettings("Amux", "https://api.amux.ai/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "code0",
    settingsConfig: opencodeSettings("Code0", "https://code0.ai/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "nekocode",
    settingsConfig: opencodeSettings("NekoCode", "https://nekocode.ai/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "volcengine-agentplan",
    settingsConfig: opencodeSettings(
      "火山Agentplan",
      "https://ark.cn-beijing.volces.com/api/coding/v3",
      { "ark-code-latest": { name: "Ark Code Latest" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "byteplus",
    settingsConfig: opencodeSettings(
      "BytePlus",
      "https://ark.ap-southeast.bytepluses.com/api/coding/v3",
      { "ark-code-latest": { name: "Ark Code Latest" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "doubaoseed",
    settingsConfig: opencodeSettings(
      "DouBaoSeed",
      "https://ark.cn-beijing.volces.com/api/v3",
      { "doubao-seed-2-1-pro-260628": { name: "Doubao Seed 2.1 Pro" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "ccsub",
    settingsConfig: opencodeSettings("CCSub", "https://www.ccsub.net/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "subrouter",
    settingsConfig: opencodeSettings("SubRouter", "https://subrouter.ai/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "unity2-ai",
    settingsConfig: opencodeSettings("Unity2.ai", "https://api.unity2.ai/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "deepseek",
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
    templateValues: apiKeyTemplate("sk-..."),
  },
  {
    vendorId: "zhipu-glm",
    settingsConfig: opencodeSettings(
      "Zhipu GLM",
      "https://open.bigmodel.cn/api/coding/paas/v4",
      { "glm-5.1": { name: "GLM-5.1" } },
    ),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://open.bigmodel.cn/api/coding/paas/v4",
    ),
  },
  {
    vendorId: "zhipu-glm-en",
    settingsConfig: opencodeSettings(
      "Zhipu GLM en",
      "https://api.z.ai/api/coding/paas/v4",
      { "glm-5.1": { name: "GLM-5.1" } },
    ),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://api.z.ai/api/coding/paas/v4",
    ),
  },
  {
    vendorId: "bailian",
    apiKeyUrl: "https://bailian.console.aliyun.com/#/api-key",
    settingsConfig: opencodeSettings(
      "Bailian",
      "https://dashscope.aliyuncs.com/compatible-mode/v1",
      {},
    ),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://dashscope.aliyuncs.com/compatible-mode/v1",
      "sk-...",
    ),
  },
  {
    vendorId: "kimi",
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    settingsConfig: opencodeSettings("Kimi", "https://api.moonshot.cn/v1", {
      "kimi-k2.7-code": { name: "Kimi K2.7 Code" },
    }),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://api.moonshot.cn/v1",
      "sk-...",
    ),
  },
  {
    vendorId: "kimi-for-coding",
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    settingsConfig: opencodeSettings(
      "Kimi For Coding",
      "https://api.kimi.com/coding/v1",
      { "kimi-for-coding": { name: "Kimi For Coding" } },
      "@ai-sdk/anthropic",
    ),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://api.kimi.com/coding/v1",
      "sk-...",
    ),
  },
  {
    vendorId: "stepfun",
    settingsConfig: opencodeSettings(
      "StepFun",
      "https://api.stepfun.com/step_plan/v1",
      {
        "step-3.5-flash-2603": { name: "Step 3.5 Flash 2603" },
        "step-3.5-flash": { name: "Step 3.5 Flash" },
      },
    ),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://api.stepfun.com/step_plan/v1",
      "step-...",
    ),
  },
  {
    vendorId: "stepfun-en",
    settingsConfig: {
      npm: "@ai-sdk/openai-compatible",
      name: "StepFun en",
      options: { baseURL: "https://api.stepfun.ai/step_plan/v1", apiKey: "" },
      models: {
        "step-3.5-flash-2603": { name: "Step 3.5 Flash 2603" },
        "step-3.5-flash": { name: "Step 3.5 Flash" },
      },
    },
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://api.stepfun.ai/step_plan/v1",
      "step-...",
    ),
    endpointCandidates: undefined,
  },
  {
    vendorId: "stepfun-step-plan",
    settingsConfig: opencodeSettings(
      "StepFun Step Plan",
      "https://api.stepfun.com/step_plan/v1",
      { "step-3.5-flash": { name: "Step 3.5 Flash" } },
    ),
    templateValues: apiKeyTemplate("step-..."),
  },
  {
    vendorId: "modelscope",
    apiKeyUrl: "https://modelscope.cn/my/myaccesstoken",
    settingsConfig: opencodeSettings(
      "ModelScope",
      "https://api-inference.modelscope.cn/v1",
      { "ZhipuAI/GLM-5.1": { name: "GLM-5.1" } },
    ),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://api-inference.modelscope.cn/v1",
    ),
  },
  {
    vendorId: "kat-coder",
    settingsConfig: opencodeSettings(
      "KAT-Coder",
      "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
      { "KAT-Coder-Pro": { name: "KAT-Coder Pro" } },
    ),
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
  },
  {
    vendorId: "longcat",
    settingsConfig: opencodeSettings(
      "Longcat",
      "https://api.longcat.chat/openai/v1",
      {
        "LongCat-2.0": {
          name: "LongCat 2.0",
          options: { thinking: { type: "disabled" } },
        },
      },
    ),
    templateValues: baseUrlTemplate(
      "baseURL",
      "https://api.longcat.chat/openai/v1",
    ),
  },
  {
    vendorId: "minimax",
    settingsConfig: opencodeSettings("MiniMax", "https://api.minimaxi.com/v1", {
      "MiniMax-M2.7": { name: "MiniMax M2.7" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "minimax-en",
    settingsConfig: opencodeSettings(
      "MiniMax en",
      "https://api.minimax.io/v1",
      { "MiniMax-M2.7": { name: "MiniMax M2.7" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "bailing",
    settingsConfig: opencodeSettings("BaiLing", "https://api.tbox.cn/v1", {
      "Ling-2.5-1T": { name: "Ling 2.5-1T" },
    }),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "xiaomi-mimo",
    settingsConfig: opencodeSettings(
      "Xiaomi MiMo",
      "https://api.xiaomimimo.com/v1",
      {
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
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "xiaomi-mimo-token-plan-china",
    settingsConfig: opencodeSettings(
      "Xiaomi MiMo Token Plan (China)",
      "https://token-plan-cn.xiaomimimo.com/v1",
      {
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
    ),
    templateValues: apiKeyTemplate("tp-...", "Token Plan API Key"),
  },

  {
    vendorId: "opencode-go",
    settingsConfig: opencodeSettings(
      "OpenCode Go",
      "https://opencode.ai/zen/go/v1",
      {
        "glm-5.2": { name: "GLM 5.2" },
        "kimi-k2.7-code": { name: "Kimi K2.7 Code" },
        "deepseek-v4-pro": { name: "DeepSeek V4 Pro" },
        "deepseek-v4-flash": { name: "DeepSeek V4 Flash" },
        "mimo-v2.5-pro": { name: "MiMo V2.5 Pro" },
      },
    ),
    templateValues: apiKeyTemplate(),
    endpointCandidates: undefined,
  },
  {
    vendorId: "aihubmix",
    settingsConfig: opencodeSettings(
      "AiHubMix",
      "https://aihubmix.com/v1",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "cherryin",
    settingsConfig: opencodeSettings(
      "CherryIN",
      "https://open.cherryin.net/v1",
      {
        "anthropic/claude-sonnet-5": { name: "Claude Sonnet 5" },
        "anthropic/claude-opus-4.8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
    endpointCandidates: undefined,
  },
  {
    vendorId: "dmxapi",
    settingsConfig: opencodeSettings(
      "DMXAPI",
      "https://www.dmxapi.cn/v1",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "openrouter",
    settingsConfig: opencodeSettings(
      "OpenRouter",
      "https://openrouter.ai/api/v1",
      {
        "anthropic/claude-sonnet-5": { name: "Claude Sonnet 5" },
        "anthropic/claude-opus-4.8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate("sk-or-..."),
  },
  {
    vendorId: "therouter",
    settingsConfig: opencodeSettings(
      "TheRouter",
      "https://api.therouter.ai/v1",
      {
        "anthropic/claude-sonnet-5": { name: "Claude Sonnet 5" },
        "openai/gpt-5.3-codex": { name: "GPT-5.3 Codex" },
        "openai/gpt-5.2": { name: "GPT-5.2" },
        "google/gemini-3.5-flash": { name: "Gemini 3.5 Flash" },
        "qwen/qwen3-coder-480b": { name: "Qwen3 Coder 480B" },
      },
    ),
    templateValues: apiKeyTemplate("sk-..."),
    endpointCandidates: undefined,
  },
  {
    vendorId: "novita-ai",
    settingsConfig: opencodeSettings(
      "Novita AI",
      "https://api.novita.ai/openai",
      { "zai-org/glm-5.1": { name: "GLM-5.1" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "nvidia",
    settingsConfig: opencodeSettings(
      "Nvidia",
      "https://integrate.api.nvidia.com/v1",
      { "moonshotai/kimi-k2.5": { name: "Kimi K2.5" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "pipellm",
    settingsConfig: opencodeSettings(
      "PIPELLM",
      "https://cc-api.pipellm.ai",
      {
        "claude-opus-4-8": { name: "claude-opus-4-8" },
        "claude-sonnet-5": { name: "claude-sonnet-5" },
        "claude-haiku-4-5-20251001": { name: "claude-haiku-4-5-20251001" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate("pipe-..."),
  },

  {
    vendorId: "packycode",
    settingsConfig: opencodeSettings(
      "PackyCode",
      "https://www.packyapi.com/v1",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "apikey-fun",
    settingsConfig: opencodeSettings(
      "APIKEY.FUN",
      "https://api.apikey.fun/v1",
      {
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-haiku-4-5": { name: "Claude Haiku 4.5" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
    endpointCandidates: undefined,
  },
  {
    vendorId: "apinebula",
    settingsConfig: opencodeSettings("APINebula", "https://apinebula.com/v1", {
      "gpt-5.5": { name: "GPT-5.5" },
    }),
    templateValues: apiKeyTemplate(),
    endpointCandidates: undefined,
  },
  {
    vendorId: "atlascloud",
    settingsConfig: opencodeSettings(
      "AtlasCloud",
      "https://api.atlascloud.ai/v1",
      { "zai-org/glm-5.1": { name: "GLM 5.1" } },
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "sudocode",
    settingsConfig: opencodeSettings(
      "SudoCode",
      "https://api.sudocode.chat/v1",
      { "gpt-5.6-sol": { name: "GPT-5.6 Sol" } },
      "@ai-sdk/openai",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "cubence",
    settingsConfig: opencodeSettings(
      "Cubence",
      "https://api.cubence.com/v1",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "aigocode",
    settingsConfig: opencodeSettings(
      "AIGoCode",
      "https://api.aigocode.com",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
    endpointCandidates: undefined,
  },
  {
    vendorId: "rightcode",
    settingsConfig: opencodeSettings(
      "RightCode",
      "https://right.codes/codex/v1",
      { "gpt-5.5": { name: "GPT-5.5" } },
      "@ai-sdk/openai",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "aicodemirror",
    settingsConfig: opencodeSettings(
      "AICodeMirror",
      "https://api.aicodemirror.com/api/claudecode",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4.8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "claudecn",
    settingsConfig: opencodeSettings(
      "ClaudeCN",
      "https://claudecn.top",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
        "claude-haiku-4-5": { name: "Claude Haiku 4.5" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "runapi",
    settingsConfig: opencodeSettings(
      "RunAPI",
      "https://runapi.co",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
        "claude-haiku-4-5": { name: "Claude Haiku 4.5" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "crazyrouter",
    settingsConfig: opencodeSettings(
      "CrazyRouter",
      "https://cn.crazyrouter.com",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
    endpointCandidates: undefined,
  },
  {
    vendorId: "sssaicode",
    settingsConfig: opencodeSettings(
      "SSSAiCode",
      "https://node-hk.sssaicodeapi.com/api/v1",
      {
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
    endpointCandidates: undefined,
  },
  {
    vendorId: "micu",
    settingsConfig: opencodeSettings(
      "Micu",
      "https://www.micuapi.ai/v1",
      {
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "etok-ai",
    settingsConfig: opencodeSettings(
      "ETok",
      "https://api.etok.ai/v1",
      {
        "claude-opus-4-8": { name: "Claude Opus 4.8" },
        "claude-sonnet-5": { name: "Claude Sonnet 5" },
      },
      "@ai-sdk/anthropic",
    ),
    templateValues: apiKeyTemplate(),
  },
  {
    vendorId: "e-flowcode",
    settingsConfig: {
      npm: "@ai-sdk/openai",
      options: { apiKey: "", baseURL: "https://e-flowcode.cc/v1" },
      models: {
        "gpt-5.2-codex": { name: "gpt-5.2-codex" },
        "gpt-5.3-codex": { name: "gpt-5.3-codex" },
      },
    },
    templateValues: apiKeyTemplate("sk-..."),
    endpointCandidates: undefined,
  },
  {
    vendorId: "aws-bedrock",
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
        "global.anthropic.claude-sonnet-5": { name: "Claude Sonnet 5" },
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
    vendorId: "oh-my-opencode",
    settingsConfig: { npm: "", options: {}, models: {} },
    isCustomTemplate: true,
  },
  {
    vendorId: "oh-my-opencode-slim",
    settingsConfig: { npm: "", options: {}, models: {} },
    isCustomTemplate: true,
  },
];

export const opencodeProviderPresets: OpenCodeProviderPreset[] = resolvePresets(
  "opencode",
  opencodeProviderPresetsSpecs,
);
