import type { ProviderCategory, OpenCodeProviderConfig } from "../types";
import type { PresetTheme, TemplateValueConfig } from "./claudeProviderPresets";
import { buildPresets } from "./presetFactory";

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

export const opencodeProviderPresets: OpenCodeProviderPreset[] =
  buildPresets<OpenCodeProviderPreset>("opencode", [
    [
      "shengsuanyun",
      {
        nl: [
          ["anthropic/claude-opus-4.8", "Claude Opus 4.8"],
          ["anthropic/claude-sonnet-5", "Claude Sonnet 5"],
        ],
      },
    ],
    ["qiniu"],
    ["fennoai"],
    ["zetaapi"],
    ["teamorouter"],
    ["amux"],
    ["code0"],
    ["nekocode"],
    ["agentplan"],
    ["byteplus"],
    ["doubaoseed"],
    ["ccsub"],
    ["subrouter"],
    ["unity2-ai"],
    [
      "deepseek",
      null,
      {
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
      },
    ],
    [
      "zhipu-glm",
      {
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://open.bigmodel.cn/api/coding/paas/v4",
            defaultValue: "https://open.bigmodel.cn/api/coding/paas/v4",
            editorValue: "",
          },
          apiKey: { label: "API Key", placeholder: "", editorValue: "" },
        },
      },
    ],
    [
      "zhipu-glm-en",
      {
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://api.z.ai/api/coding/paas/v4",
            defaultValue: "https://api.z.ai/api/coding/paas/v4",
            editorValue: "",
          },
          apiKey: { label: "API Key", placeholder: "", editorValue: "" },
        },
      },
    ],
    [
      "bailian",
      { nl: [] },
      { apiKeyUrl: "https://bailian.console.aliyun.com/#/api-key" },
    ],
    [
      "kimi",
      {
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://api.moonshot.cn/v1",
            defaultValue: "https://api.moonshot.cn/v1",
            editorValue: "",
          },
          apiKey: { label: "API Key", placeholder: "sk-...", editorValue: "" },
        },
      },
      { apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch" },
    ],
    [
      "kimi-for-coding",
      {
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://api.kimi.com/coding/v1",
            defaultValue: "https://api.kimi.com/coding/v1",
            editorValue: "",
          },
          apiKey: { label: "API Key", placeholder: "sk-...", editorValue: "" },
        },
      },
      { apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch" },
    ],
    [
      "stepfun",
      {
        nl: [
          ["step-3.5-flash-2603", "Step 3.5 Flash 2603"],
          ["step-3.5-flash", "Step 3.5 Flash"],
        ],
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://api.stepfun.com/step_plan/v1",
            defaultValue: "https://api.stepfun.com/step_plan/v1",
            editorValue: "",
          },
          apiKey: {
            label: "API Key",
            placeholder: "step-...",
            editorValue: "",
          },
        },
      },
    ],
    [
      "stepfun-en",
      {
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://api.stepfun.ai/step_plan/v1",
            defaultValue: "https://api.stepfun.ai/step_plan/v1",
            editorValue: "",
          },
          apiKey: {
            label: "API Key",
            placeholder: "step-...",
            editorValue: "",
          },
        },
      },
      {
        settingsConfig: {
          npm: "@ai-sdk/openai-compatible",
          name: "StepFun en",
          options: {
            baseURL: "https://api.stepfun.ai/step_plan/v1",
            apiKey: "",
          },
          models: {
            "step-3.5-flash-2603": { name: "Step 3.5 Flash 2603" },
            "step-3.5-flash": { name: "Step 3.5 Flash" },
          },
        },
      },
    ],
    ["stepfun_step_plan"],
    [
      "modelscope",
      {
        nl: [["ZhipuAI/GLM-5.1", "GLM-5.1"]],
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://api-inference.modelscope.cn/v1",
            defaultValue: "https://api-inference.modelscope.cn/v1",
            editorValue: "",
          },
          apiKey: { label: "API Key", placeholder: "", editorValue: "" },
        },
      },
      { apiKeyUrl: "https://modelscope.cn/my/myaccesstoken" },
    ],
    [
      "kat-coder",
      {
        nl: [["KAT-Coder-Pro", "KAT-Coder Pro"]],
        tv: {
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
    ],
    [
      "longcat",
      {
        tv: {
          baseURL: {
            label: "Base URL",
            placeholder: "https://api.longcat.chat/openai/v1",
            defaultValue: "https://api.longcat.chat/openai/v1",
            editorValue: "",
          },
          apiKey: { label: "API Key", placeholder: "", editorValue: "" },
        },
      },
      {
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
      },
    ],
    [
      "minimax",
      null,
      { theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" } },
    ],
    [
      "minimax-en",
      null,
      { theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" } },
    ],
    ["bailing", { nl: [["Ling-2.5-1T", "Ling 2.5-1T"]] }],
    [
      "xiaomi-mimo",
      null,
      {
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
      },
    ],
    [
      "xiaomi-mimo-token-plan-china",
      null,
      {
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
      },
    ],
    ["opencode-go"],
    [
      "aihubmix",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "cherryin",
      {
        nl: [
          ["anthropic/claude-sonnet-5", "Claude Sonnet 5"],
          ["anthropic/claude-opus-4.8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "dmxapi",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "openrouter",
      {
        nl: [
          ["anthropic/claude-sonnet-5", "Claude Sonnet 5"],
          ["anthropic/claude-opus-4.8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "therouter",
      {
        nl: [
          ["anthropic/claude-sonnet-5", "Claude Sonnet 5"],
          ["openai/gpt-5.3-codex", "GPT-5.3 Codex"],
          ["openai/gpt-5.2", "GPT-5.2"],
          ["google/gemini-3.5-flash", "Gemini 3.5 Flash"],
          ["qwen/qwen3-coder-480b", "Qwen3 Coder 480B"],
        ],
      },
    ],
    [
      "novita-ai",
      { nl: [["zai-org/glm-5.1", "GLM-5.1"]] },
      {
        templateValues: {
          apiKey: { label: "API Key", placeholder: "", editorValue: "" },
        },
      },
    ],
    [
      "nvidia",
      { nl: [["moonshotai/kimi-k2.5", "Kimi K2.5"]] },
      {
        templateValues: {
          apiKey: { label: "API Key", placeholder: "", editorValue: "" },
        },
      },
    ],
    [
      "pipellm",
      {
        nl: [
          ["claude-opus-4-8", "claude-opus-4-8"],
          ["claude-sonnet-5", "claude-sonnet-5"],
          ["claude-haiku-4-5-20251001", "claude-haiku-4-5-20251001"],
        ],
      },
    ],
    [
      "packycode",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
        ],
      },
    ],
    ["apikey-fun", { nu: "https://api.apikey.fun/v1" }],
    ["apinebula"],
    ["atlascloud"],
    ["sudocode"],
    [
      "cubence",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "aigocode",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
        ],
      },
    ],
    ["rightcode", { nl: [["gpt-5.5", "GPT-5.5"]] }],
    [
      "aicodemirror",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4.8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "claudecn",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
          ["claude-haiku-4-5", "Claude Haiku 4.5"],
        ],
      },
    ],
    [
      "runapi",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
          ["claude-haiku-4-5", "Claude Haiku 4.5"],
        ],
      },
    ],
    [
      "crazyrouter",
      {
        nu: "https://cn.crazyrouter.com",
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "sssaicode",
      {
        nl: [
          ["claude-sonnet-5", "Claude Sonnet 5"],
          ["claude-opus-4-8", "Claude Opus 4.8"],
        ],
      },
    ],
    [
      "micu",
      {
        nl: [
          ["claude-opus-4-8", "Claude Opus 4.8"],
          ["claude-sonnet-5", "Claude Sonnet 5"],
        ],
      },
    ],
    [
      "etok-ai",
      null,
      {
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
      },
    ],
    [
      "e-flowcode",
      null,
      {
        settingsConfig: {
          npm: "@ai-sdk/openai",
          options: { apiKey: "", baseURL: "https://e-flowcode.cc/v1" },
          models: {
            "gpt-5.2-codex": { name: "gpt-5.2-codex" },
            "gpt-5.3-codex": { name: "gpt-5.3-codex" },
          },
        },
      },
    ],
    [
      "aws-bedrock",
      null,
      {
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
      },
    ],
    [
      "oh_my_opencode",
      null,
      {
        settingsConfig: { npm: "", options: {}, models: {} },
        templateValues: undefined,
      },
    ],
    [
      "oh_my_opencode_slim",
      null,
      {
        settingsConfig: { npm: "", options: {}, models: {} },
        templateValues: undefined,
      },
    ],
  ]);
