/**
 * OpenClaw provider presets configuration
 * OpenClaw uses models.providers structure with custom provider configs
 */
import type {
  OpenClawProviderConfig,
  OpenClawDefaultModel,
  OpenClawModel,
} from "../types";
import type { TemplateValueConfig } from "./claudeProviderPresets";
import {
  apiKeyTemplate,
  baseUrlTemplate,
  resolvePresets,
  type PresetSpec,
  type VendorPresetBase,
} from "./presets/resolve";

/** Suggested default model configuration for a preset */
export interface OpenClawSuggestedDefaults {
  /** Default model config to apply (agents.defaults.model) */
  model?: OpenClawDefaultModel;
  /** Model catalog entries to add (agents.defaults.models) */
  modelCatalog?: Record<string, { alias?: string }>;
}

/** Vendor metadata (name, URLs, partner flags, icon, ...) comes from VendorPresetBase. */
export interface OpenClawProviderPreset extends VendorPresetBase {
  /** OpenClaw settings_config structure */
  settingsConfig: OpenClawProviderConfig;
  /** Template variable definitions */
  templateValues?: Record<string, TemplateValueConfig>;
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

/** `settingsConfig` for a provider speaking the `api` protocol. */
function openclawSettings(
  api: string,
  baseUrl: string,
  models: OpenClawModel[],
): OpenClawProviderConfig {
  return { baseUrl, apiKey: "", api, models };
}

/** Suggest a single default model (`ref` is "<provider-key>/<model-id>"). */
function suggestModel(ref: string, alias: string): OpenClawSuggestedDefaults {
  return { model: { primary: ref }, modelCatalog: { [ref]: { alias } } };
}

/**
 * OpenClaw provider presets list
 */
const openclawProviderPresetsSpecs: PresetSpec<OpenClawProviderPreset>[] = [
  {
    vendorId: "shengsuanyun",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://router.shengsuanyun.com/api",
      [
        {
          id: "anthropic/claude-opus-4.8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "anthropic/claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "shengsuanyun/anthropic/claude-opus-4.8",
        fallbacks: ["shengsuanyun/anthropic/claude-sonnet-5"],
      },
      modelCatalog: {
        "shengsuanyun/anthropic/claude-opus-4.8": { alias: "Opus" },
        "shengsuanyun/anthropic/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "volcengine-agentplan",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://ark.cn-beijing.volces.com/api/coding/v3",
      [
        {
          id: "ark-code-latest",
          name: "Ark Code Latest",
          contextWindow: 256000,
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel(
      "ark_agentplan/ark-code-latest",
      "Ark Code",
    ),
  },
  {
    vendorId: "byteplus",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://ark.ap-southeast.bytepluses.com/api/coding/v3",
      [
        {
          id: "ark-code-latest",
          name: "Ark Code Latest",
          contextWindow: 256000,
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("byteplus/ark-code-latest", "Ark Code"),
  },
  {
    vendorId: "doubaoseed",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://ark.cn-beijing.volces.com/api/v3",
      [
        {
          id: "doubao-seed-2-1-pro-260628",
          name: "DouBao Seed 2.1 Pro",
          contextWindow: 262144,
          cost: { input: 0.84, output: 4.2 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel(
      "doubaoseed/doubao-seed-2-1-pro-260628",
      "DouBao",
    ),
  },
  {
    vendorId: "ccsub",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://www.ccsub.net/v1",
      [
        {
          id: "gpt-5.5",
          name: "GPT-5.5",
          contextWindow: 400000,
          cost: { input: 5, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("ccsub/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "subrouter",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://subrouter.ai/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("subrouter/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "qiniu",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.qnaigc.com/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("qiniu/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "fennoai",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.fenno.ai/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("fenno/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "zetaapi",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.zetaapi.ai/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("zetaapi/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "teamorouter",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.teamorouter.com/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("teamorouter/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "amux",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.amux.ai/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("amux/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "code0",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://code0.ai/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("code0/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "nekocode",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://nekocode.ai/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5", contextWindow: 400000 }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("nekocode/gpt-5.5", "GPT-5.5"),
  },
  {
    vendorId: "unity2-ai",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.unity2.ai/v1",
      [
        {
          id: "gpt-5.5",
          name: "GPT-5.5",
          contextWindow: 400000,
          cost: { input: 5, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("unity2/gpt-5.5", "GPT-5.5"),
  },
  // ========== Chinese Officials ==========
  {
    vendorId: "deepseek",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.deepseek.com/v1",
      [
        {
          id: "deepseek-v4-pro",
          name: "DeepSeek V4 Pro",
          contextWindow: 1000000,
          cost: { input: 1.68, output: 3.36 },
        },
        {
          id: "deepseek-v4-flash",
          name: "DeepSeek V4 Flash",
          contextWindow: 1000000,
          cost: { input: 0.14, output: 0.28 },
        },
      ],
    ),
    templateValues: apiKeyTemplate("sk-..."),
    suggestedDefaults: {
      model: {
        primary: "deepseek/deepseek-v4-flash",
        fallbacks: ["deepseek/deepseek-v4-pro"],
      },
      modelCatalog: {
        "deepseek/deepseek-v4-flash": { alias: "Flash" },
        "deepseek/deepseek-v4-pro": { alias: "Pro" },
      },
    },
  },
  {
    vendorId: "zhipu-glm",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://open.bigmodel.cn/api/coding/paas/v4",
      [
        {
          id: "glm-5.1",
          name: "GLM-5.1",
          contextWindow: 128000,
          cost: { input: 0.001, output: 0.001 },
        },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://open.bigmodel.cn/api/coding/paas/v4",
    ),
    suggestedDefaults: suggestModel("zhipu/glm-5.1", "GLM"),
  },
  {
    vendorId: "zhipu-glm-en",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.z.ai/api/coding/paas/v4",
      [
        {
          id: "glm-5.1",
          name: "GLM-5.1",
          contextWindow: 128000,
          cost: { input: 0.001, output: 0.001 },
        },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://api.z.ai/api/coding/paas/v4",
    ),
    suggestedDefaults: suggestModel("zhipu-en/glm-5.1", "GLM"),
  },
  {
    vendorId: "qwen-coder",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://dashscope.aliyuncs.com/compatible-mode/v1",
      [
        {
          id: "qwen3.5-plus",
          name: "Qwen3.5 Plus",
          contextWindow: 32000,
          cost: { input: 0.002, output: 0.006 },
        },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://dashscope.aliyuncs.com/compatible-mode/v1",
      "sk-...",
    ),
    suggestedDefaults: suggestModel("qwen/qwen3.5-plus", "Qwen"),
  },
  {
    vendorId: "kimi",
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.moonshot.cn/v1",
      [
        {
          id: "kimi-k2.7-code",
          name: "Kimi K2.7 Code",
          contextWindow: 262144,
          cost: { input: 0.002, output: 0.006 },
        },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://api.moonshot.cn/v1",
      "sk-...",
    ),
    suggestedDefaults: suggestModel("kimi/kimi-k2.7-code", "Kimi"),
  },
  {
    vendorId: "kimi-for-coding",
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.kimi.com/v1",
      [
        {
          id: "kimi-for-coding",
          name: "Kimi For Coding",
          contextWindow: 131072,
          cost: { input: 0.002, output: 0.006 },
        },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://api.kimi.com/v1",
      "sk-...",
    ),
    suggestedDefaults: suggestModel("kimi-coding/kimi-for-coding", "Kimi"),
  },
  {
    vendorId: "stepfun",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.stepfun.com/step_plan/v1",
      [
        {
          id: "step-3.5-flash-2603",
          name: "Step 3.5 Flash 2603",
          contextWindow: 262144,
        },
        { id: "step-3.5-flash", name: "Step 3.5 Flash", contextWindow: 262144 },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://api.stepfun.com/step_plan/v1",
      "step-...",
    ),
    suggestedDefaults: {
      model: { primary: "stepfun/step-3.5-flash-2603" },
      modelCatalog: {
        "stepfun/step-3.5-flash-2603": { alias: "StepFun" },
        "stepfun/step-3.5-flash": { alias: "StepFun Flash" },
      },
    },
  },
  {
    vendorId: "stepfun-en",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.stepfun.ai/step_plan/v1",
      [
        {
          id: "step-3.5-flash-2603",
          name: "Step 3.5 Flash 2603",
          contextWindow: 262144,
        },
        { id: "step-3.5-flash", name: "Step 3.5 Flash", contextWindow: 262144 },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://api.stepfun.ai/step_plan/v1",
      "step-...",
    ),
    suggestedDefaults: {
      model: { primary: "stepfun-en/step-3.5-flash-2603" },
      modelCatalog: {
        "stepfun-en/step-3.5-flash-2603": { alias: "StepFun" },
        "stepfun-en/step-3.5-flash": { alias: "StepFun Flash" },
      },
    },
    endpointCandidates: undefined,
  },
  {
    vendorId: "minimax",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.minimaxi.com/v1",
      [
        {
          id: "MiniMax-M2.7",
          name: "MiniMax M2.7",
          contextWindow: 200000,
          cost: { input: 0.001, output: 0.004 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("minimax/MiniMax-M2.7", "MiniMax"),
  },
  {
    vendorId: "minimax-en",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.minimax.io/v1",
      [
        {
          id: "MiniMax-M2.7",
          name: "MiniMax M2.7",
          contextWindow: 200000,
          cost: { input: 0.001, output: 0.004 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("minimax-en/MiniMax-M2.7", "MiniMax"),
  },
  {
    vendorId: "kat-coder",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/openai",
      [
        {
          id: "KAT-Coder-Pro",
          name: "KAT-Coder Pro",
          contextWindow: 128000,
          cost: { input: 0.002, output: 0.006 },
        },
      ],
    ),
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
    suggestedDefaults: suggestModel("katcoder/KAT-Coder-Pro", "KAT-Coder"),
  },
  {
    vendorId: "longcat",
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
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://api.longcat.chat/openai/v1",
    ),
    suggestedDefaults: suggestModel("longcat/LongCat-2.0", "LongCat"),
  },
  {
    vendorId: "bailing",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.tbox.cn/v1",
      [
        {
          id: "Ling-2.5-1T",
          name: "Ling 2.5 1T",
          contextWindow: 128000,
          cost: { input: 0.001, output: 0.004 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("bailing/Ling-2.5-1T", "BaiLing"),
  },
  {
    vendorId: "xiaomi-mimo",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.xiaomimimo.com/v1",
      [
        {
          id: "mimo-v2.5-pro",
          name: "MiMo V2.5 Pro",
          reasoning: true,
          input: ["text"],
          contextWindow: 1048576,
          maxTokens: 131072,
          cost: { input: 1, output: 3, cacheRead: 0.2, cacheWrite: 0 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("xiaomimimo/mimo-v2.5-pro", "MiMo"),
  },
  {
    vendorId: "xiaomi-mimo-token-plan-china",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://token-plan-cn.xiaomimimo.com/v1",
      [
        {
          id: "mimo-v2.5-pro",
          name: "MiMo V2.5 Pro",
          reasoning: true,
          input: ["text"],
          contextWindow: 1048576,
          maxTokens: 131072,
        },
        {
          id: "mimo-v2.5",
          name: "MiMo V2.5",
          reasoning: true,
          input: ["text", "image"],
          contextWindow: 1048576,
          maxTokens: 131072,
        },
      ],
    ),
    templateValues: apiKeyTemplate("tp-...", "Token Plan API Key"),
    suggestedDefaults: {
      model: { primary: "xiaomi-mimo-token-plan/mimo-v2.5-pro" },
      modelCatalog: {
        "xiaomi-mimo-token-plan/mimo-v2.5-pro": {
          alias: "MiMo Token Plan (China)",
        },
        "xiaomi-mimo-token-plan/mimo-v2.5": {
          alias: "MiMo Token Plan (China) Multimodal",
        },
      },
    },
  },

  // ========== Aggregators ==========
  {
    vendorId: "aihubmix",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://aihubmix.com",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "aihubmix/claude-opus-4-8",
        fallbacks: ["aihubmix/claude-sonnet-5"],
      },
      modelCatalog: {
        "aihubmix/claude-opus-4-8": { alias: "Opus" },
        "aihubmix/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "cherryin",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://open.cherryin.net",
      [
        {
          id: "anthropic/claude-opus-4.8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
        },
        {
          id: "anthropic/claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "cherryin/anthropic/claude-opus-4.8",
        fallbacks: ["cherryin/anthropic/claude-sonnet-5"],
      },
      modelCatalog: {
        "cherryin/anthropic/claude-opus-4.8": { alias: "Opus" },
        "cherryin/anthropic/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
    endpointCandidates: undefined,
  },
  {
    vendorId: "dmxapi",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://www.dmxapi.cn",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "dmxapi/claude-opus-4-8",
        fallbacks: ["dmxapi/claude-sonnet-5"],
      },
      modelCatalog: {
        "dmxapi/claude-opus-4-8": { alias: "Opus" },
        "dmxapi/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "claudecn",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://claudecn.top",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
        },
        {
          id: "claude-haiku-4-5",
          name: "Claude Haiku 4.5",
          contextWindow: 200000,
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: { primary: "claudecn/claude-sonnet-5" },
      modelCatalog: {
        "claudecn/claude-opus-4-8": { alias: "Opus" },
        "claudecn/claude-sonnet-5": { alias: "Sonnet" },
        "claudecn/claude-haiku-4-5": { alias: "Haiku" },
      },
    },
  },
  {
    vendorId: "runapi",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://runapi.co",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
        },
        {
          id: "claude-haiku-4-5",
          name: "Claude Haiku 4.5",
          contextWindow: 200000,
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: { primary: "runapi/claude-sonnet-5" },
      modelCatalog: {
        "runapi/claude-opus-4-8": { alias: "Opus" },
        "runapi/claude-sonnet-5": { alias: "Sonnet" },
        "runapi/claude-haiku-4-5": { alias: "Haiku" },
      },
    },
  },
  {
    vendorId: "openrouter",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://openrouter.ai/api/v1",
      [
        {
          id: "anthropic/claude-opus-4.8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "anthropic/claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate("sk-or-..."),
    suggestedDefaults: {
      model: {
        primary: "openrouter/anthropic/claude-opus-4.8",
        fallbacks: ["openrouter/anthropic/claude-sonnet-5"],
      },
      modelCatalog: {
        "openrouter/anthropic/claude-opus-4.8": { alias: "Opus" },
        "openrouter/anthropic/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "therouter",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.therouter.ai/v1",
      [
        {
          id: "anthropic/claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15, cacheRead: 0.3, cacheWrite: 3.75 },
        },
        {
          id: "openai/gpt-5.3-codex",
          name: "GPT-5.3 Codex",
          contextWindow: 400000,
          cost: { input: 5, output: 40, cacheRead: 0.5 },
        },
        {
          id: "openai/gpt-5.2",
          name: "GPT-5.2",
          contextWindow: 400000,
          cost: { input: 1.75, output: 14, cacheRead: 0.175 },
        },
        {
          id: "google/gemini-3.5-flash",
          name: "Gemini 3.5 Flash",
          contextWindow: 1000000,
          cost: { input: 1.5, output: 9, cacheRead: 0.15 },
        },
        {
          id: "qwen/qwen3-coder-480b",
          name: "Qwen3 Coder 480B",
          contextWindow: 262144,
          cost: { input: 0.6, output: 2.35 },
        },
      ],
    ),
    templateValues: apiKeyTemplate("sk-..."),
    suggestedDefaults: {
      model: {
        primary: "therouter/anthropic/claude-sonnet-5",
        fallbacks: [
          "therouter/openai/gpt-5.2",
          "therouter/google/gemini-3.5-flash",
        ],
      },
      modelCatalog: {
        "therouter/anthropic/claude-sonnet-5": { alias: "Sonnet" },
        "therouter/openai/gpt-5.2": { alias: "GPT-5.2" },
        "therouter/google/gemini-3.5-flash": { alias: "Gemini Flash" },
        "therouter/openai/gpt-5.3-codex": { alias: "Codex" },
        "therouter/qwen/qwen3-coder-480b": { alias: "Qwen Coder" },
      },
    },
    endpointCandidates: undefined,
  },
  {
    vendorId: "modelscope",
    apiKeyUrl: "https://modelscope.cn/my/myaccesstoken",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api-inference.modelscope.cn/v1",
      [
        {
          id: "ZhipuAI/GLM-5.1",
          name: "GLM-5.1",
          contextWindow: 128000,
          cost: { input: 0.001, output: 0.001 },
        },
      ],
    ),
    templateValues: baseUrlTemplate(
      "baseUrl",
      "https://api-inference.modelscope.cn/v1",
    ),
    suggestedDefaults: suggestModel("modelscope/ZhipuAI/GLM-5.1", "GLM"),
  },
  {
    vendorId: "siliconflow",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.siliconflow.cn/v1",
      [
        {
          id: "Pro/MiniMaxAI/MiniMax-M2.7",
          name: "MiniMax M2.7",
          contextWindow: 200000,
          cost: { input: 0.001, output: 0.004 },
        },
      ],
    ),
    templateValues: apiKeyTemplate("sk-..."),
    suggestedDefaults: suggestModel(
      "siliconflow/Pro/MiniMaxAI/MiniMax-M2.7",
      "MiniMax",
    ),
  },
  {
    vendorId: "siliconflow-en",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.siliconflow.com/v1",
      [
        {
          id: "MiniMaxAI/MiniMax-M2.7",
          name: "MiniMax M2.7",
          contextWindow: 200000,
          cost: { input: 0.001, output: 0.004 },
        },
      ],
    ),
    templateValues: apiKeyTemplate("sk-..."),
    suggestedDefaults: suggestModel(
      "siliconflow-en/MiniMaxAI/MiniMax-M2.7",
      "MiniMax",
    ),
  },
  {
    vendorId: "novita-ai",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.novita.ai/openai",
      [
        {
          id: "zai-org/glm-5.1",
          name: "GLM-5.1",
          contextWindow: 202800,
          cost: { input: 1, output: 3.2, cacheRead: 0.2 },
        },
      ],
    ),
    templateValues: apiKeyTemplate("sk-..."),
    suggestedDefaults: suggestModel("novita/zai-org/glm-5.1", "GLM-5.1"),
  },
  {
    vendorId: "nvidia",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://integrate.api.nvidia.com/v1",
      [
        {
          id: "moonshotai/kimi-k2.5",
          name: "Kimi K2.5",
          contextWindow: 131072,
          cost: { input: 0.002, output: 0.006 },
        },
      ],
    ),
    templateValues: apiKeyTemplate("nvapi-..."),
    suggestedDefaults: suggestModel("nvidia/moonshotai/kimi-k2.5", "Kimi"),
  },
  {
    vendorId: "pipellm",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://cc-api.pipellm.ai",
      [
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
    ),
    templateValues: apiKeyTemplate("pipe-..."),
    suggestedDefaults: {
      model: {
        primary: "pipellm/claude-opus-4-8",
        fallbacks: ["pipellm/claude-sonnet-5"],
      },
      modelCatalog: {
        "pipellm/claude-opus-4-8": { alias: "Opus" },
        "pipellm/claude-sonnet-5": { alias: "Sonnet" },
        "pipellm/claude-haiku-4-5-20251001": { alias: "Haiku" },
      },
    },
  },

  // ========== Third Party Partners ==========
  {
    vendorId: "packycode",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://www.packyapi.com",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "packycode/claude-opus-4-8",
        fallbacks: ["packycode/claude-sonnet-5"],
      },
      modelCatalog: {
        "packycode/claude-opus-4-8": { alias: "Opus" },
        "packycode/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "apikey-fun",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://api.apikey.fun",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
        },
        {
          id: "claude-haiku-4-5",
          name: "Claude Haiku 4.5",
          contextWindow: 200000,
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "apikeyfun/claude-opus-4-8",
        fallbacks: ["apikeyfun/claude-sonnet-5"],
      },
      modelCatalog: {
        "apikeyfun/claude-opus-4-8": { alias: "Opus" },
        "apikeyfun/claude-sonnet-5": { alias: "Sonnet" },
        "apikeyfun/claude-haiku-4-5": { alias: "Haiku" },
      },
    },
    endpointCandidates: undefined,
  },
  {
    vendorId: "apinebula",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://apinebula.com/v1",
      [{ id: "gpt-5.5", name: "GPT-5.5" }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: { model: { primary: "apinebula/gpt-5.5" } },
    endpointCandidates: undefined,
  },
  {
    vendorId: "atlascloud",
    settingsConfig: openclawSettings(
      "openai-completions",
      "https://api.atlascloud.ai/v1",
      [{ id: "zai-org/glm-5.1", name: "GLM 5.1" }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: { model: { primary: "atlascloud/zai-org/glm-5.1" } },
  },
  {
    vendorId: "sudocode",
    settingsConfig: openclawSettings(
      "openai-responses",
      "https://api.sudocode.chat/v1",
      [{ id: "gpt-5.6-sol", name: "GPT-5.6 Sol" }],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: { model: { primary: "sudocode/gpt-5.6-sol" } },
  },
  {
    vendorId: "cubence",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://api.cubence.com",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "cubence/claude-opus-4-8",
        fallbacks: ["cubence/claude-sonnet-5"],
      },
      modelCatalog: {
        "cubence/claude-opus-4-8": { alias: "Opus" },
        "cubence/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "aigocode",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://api.aigocode.com",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "aigocode/claude-opus-4-8",
        fallbacks: ["aigocode/claude-sonnet-5"],
      },
      modelCatalog: {
        "aigocode/claude-opus-4-8": { alias: "Opus" },
        "aigocode/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
    endpointCandidates: undefined,
  },
  {
    vendorId: "rightcode",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://www.right.codes/claude",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "rightcode/claude-opus-4-8",
        fallbacks: ["rightcode/claude-sonnet-5"],
      },
      modelCatalog: {
        "rightcode/claude-opus-4-8": { alias: "Opus" },
        "rightcode/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "aicodemirror",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://api.aicodemirror.com/api/claudecode",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "aicodemirror/claude-opus-4-8",
        fallbacks: ["aicodemirror/claude-sonnet-5"],
      },
      modelCatalog: {
        "aicodemirror/claude-opus-4-8": { alias: "Opus" },
        "aicodemirror/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
  },
  {
    vendorId: "crazyrouter",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://cn.crazyrouter.com/v1",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "crazyrouter/claude-opus-4-8",
        fallbacks: ["crazyrouter/claude-sonnet-5"],
      },
      modelCatalog: {
        "crazyrouter/claude-opus-4-8": { alias: "Opus" },
        "crazyrouter/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
    endpointCandidates: undefined,
  },
  {
    vendorId: "sssaicode",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://node-hk.sssaicodeapi.com/api",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
        {
          id: "claude-sonnet-5",
          name: "Claude Sonnet 5",
          contextWindow: 1000000,
          cost: { input: 3, output: 15 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: {
      model: {
        primary: "sssaicode/claude-opus-4-8",
        fallbacks: ["sssaicode/claude-sonnet-5"],
      },
      modelCatalog: {
        "sssaicode/claude-opus-4-8": { alias: "Opus" },
        "sssaicode/claude-sonnet-5": { alias: "Sonnet" },
      },
    },
    endpointCandidates: undefined,
  },
  {
    vendorId: "compshare",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://api.modelverse.cn/v1",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("compshare/claude-opus-4-8", "Opus"),
    endpointCandidates: undefined,
  },
  {
    vendorId: "compshare-coding-plan",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://cp.compshare.cn/v1",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("compshare-coding/claude-opus-4-8", "Opus"),
    endpointCandidates: undefined,
  },
  {
    vendorId: "micu",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://www.micuapi.ai",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("micu/claude-opus-4-8", "Opus"),
  },
  {
    vendorId: "etok-ai",
    settingsConfig: openclawSettings(
      "anthropic-messages",
      "https://api.etok.ai",
      [
        {
          id: "claude-opus-4-8",
          name: "Claude Opus 4.8",
          contextWindow: 1000000,
          cost: { input: 5, output: 25 },
        },
      ],
    ),
    templateValues: apiKeyTemplate(),
    suggestedDefaults: suggestModel("etok/claude-opus-4-8", "Opus"),
  },
  {
    vendorId: "e-flowcode",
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
          cost: { cacheRead: 0, cacheWrite: 0, input: 0, output: 0 },
          id: "gpt-5.3-codex",
          maxTokens: 32000,
          name: "gpt-5.3-codex",
        },
        { id: "gpt-5.5", name: "gpt-5.5" },
        { id: "gpt-5.2-codex", name: "gpt-5.2-codex" },
        { id: "gpt-5.2", name: "gpt-5.2" },
      ],
    },
    templateValues: apiKeyTemplate("sk-..."),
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
    endpointCandidates: undefined,
  },
  // ========== Cloud Providers ==========
  {
    vendorId: "aws-bedrock",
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
  },
];

export const openclawProviderPresets: OpenClawProviderPreset[] = resolvePresets(
  "openclaw",
  openclawProviderPresetsSpecs,
);
