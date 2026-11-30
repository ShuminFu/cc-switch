/**
 * OpenClaw provider presets configuration
 * OpenClaw uses models.providers structure with custom provider configs
 */
import type {
  ProviderCategory,
  OpenClawProviderConfig,
  OpenClawDefaultModel,
} from "../types";
import type { PresetTheme, TemplateValueConfig } from "./claudeProviderPresets";
import { buildPresets } from "./presetFactory";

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

/**
 * OpenClaw provider presets list
 */
export const openclawProviderPresets: OpenClawProviderPreset[] =
  buildPresets<OpenClawProviderPreset>("openclaw", [
    ["shengsuanyun", { wu: "https://router.shengsuanyun.com/api" }],
    ["agentplan"],
    ["byteplus"],
    ["doubaoseed"],
    ["ccsub"],
    ["subrouter"],
    ["qiniu"],
    ["fennoai"],
    ["zetaapi"],
    ["teamorouter"],
    ["amux"],
    ["code0"],
    ["nekocode"],
    ["unity2-ai"],
    [
      "deepseek",
      { wu: "https://api.deepseek.com/v1" },
      {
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
    ],
    ["zhipu-glm", { k: "zhipu" }],
    ["zhipu-glm-en", { k: "zhipu-en" }],
    ["qwen_coder"],
    [
      "kimi",
      null,
      { apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch" },
    ],
    [
      "kimi-for-coding",
      { wu: "https://api.kimi.com/v1", k: "kimi-coding" },
      { apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch" },
    ],
    [
      "stepfun",
      null,
      {
        suggestedDefaults: {
          model: { primary: "stepfun/step-3.5-flash-2603" },
          modelCatalog: {
            "stepfun/step-3.5-flash-2603": { alias: "StepFun" },
            "stepfun/step-3.5-flash": { alias: "StepFun Flash" },
          },
        },
      },
    ],
    [
      "stepfun-en",
      null,
      {
        suggestedDefaults: {
          model: { primary: "stepfun-en/step-3.5-flash-2603" },
          modelCatalog: {
            "stepfun-en/step-3.5-flash-2603": { alias: "StepFun" },
            "stepfun-en/step-3.5-flash": { alias: "StepFun Flash" },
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
      { k: "minimax-en" },
      { theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" } },
    ],
    ["kat-coder", { k: "katcoder" }],
    [
      "longcat",
      null,
      {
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
      },
    ],
    ["bailing"],
    [
      "xiaomi-mimo",
      { k: "xiaomimimo" },
      {
        settingsConfig: {
          baseUrl: "https://api.xiaomimimo.com/v1",
          apiKey: "",
          api: "openai-completions",
          models: [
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
        },
      },
    ],
    [
      "xiaomi-mimo-token-plan-china",
      null,
      {
        settingsConfig: {
          baseUrl: "https://token-plan-cn.xiaomimimo.com/v1",
          apiKey: "",
          api: "openai-completions",
          models: [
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
        },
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
    ],
    ["aihubmix", { wu: "https://aihubmix.com" }],
    ["cherryin", { wu: "https://open.cherryin.net" }],
    ["dmxapi", { wu: "https://www.dmxapi.cn" }],
    [
      "claudecn",
      null,
      {
        suggestedDefaults: {
          model: { primary: "claudecn/claude-sonnet-5" },
          modelCatalog: {
            "claudecn/claude-opus-4-8": { alias: "Opus" },
            "claudecn/claude-sonnet-5": { alias: "Sonnet" },
            "claudecn/claude-haiku-4-5": { alias: "Haiku" },
          },
        },
      },
    ],
    [
      "runapi",
      null,
      {
        suggestedDefaults: {
          model: { primary: "runapi/claude-sonnet-5" },
          modelCatalog: {
            "runapi/claude-opus-4-8": { alias: "Opus" },
            "runapi/claude-sonnet-5": { alias: "Sonnet" },
            "runapi/claude-haiku-4-5": { alias: "Haiku" },
          },
        },
      },
    ],
    ["openrouter"],
    [
      "therouter",
      null,
      {
        settingsConfig: {
          baseUrl: "https://api.therouter.ai/v1",
          apiKey: "",
          api: "openai-completions",
          models: [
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
        },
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
      },
    ],
    [
      "modelscope",
      null,
      { apiKeyUrl: "https://modelscope.cn/my/myaccesstoken" },
    ],
    ["siliconflow"],
    ["siliconflow-en", { k: "siliconflow-en" }],
    [
      "novita-ai",
      null,
      {
        settingsConfig: {
          baseUrl: "https://api.novita.ai/openai",
          apiKey: "",
          api: "openai-completions",
          models: [
            {
              id: "zai-org/glm-5.1",
              name: "GLM-5.1",
              contextWindow: 202800,
              cost: { input: 1, output: 3.2, cacheRead: 0.2 },
            },
          ],
        },
      },
    ],
    ["nvidia"],
    [
      "pipellm",
      null,
      {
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
    ],
    ["packycode", { wu: "https://www.packyapi.com" }],
    [
      "apikey-fun",
      null,
      {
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
      },
    ],
    [
      "apinebula",
      null,
      { suggestedDefaults: { model: { primary: "apinebula/gpt-5.5" } } },
    ],
    [
      "atlascloud",
      null,
      {
        suggestedDefaults: { model: { primary: "atlascloud/zai-org/glm-5.1" } },
      },
    ],
    [
      "sudocode",
      null,
      { suggestedDefaults: { model: { primary: "sudocode/gpt-5.6-sol" } } },
    ],
    ["cubence", { wu: "https://api.cubence.com" }],
    ["aigocode"],
    ["rightcode", { wu: "https://www.right.codes/claude" }],
    ["aicodemirror"],
    ["crazyrouter"],
    ["sssaicode", { wu: "https://node-hk.sssaicodeapi.com/api" }],
    ["compshare"],
    ["compshare-coding-plan", { k: "compshare-coding" }],
    ["micu", { wu: "https://www.micuapi.ai" }],
    ["etok-ai", { wu: "https://api.etok.ai" }],
    [
      "e-flowcode",
      null,
      {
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
      },
    ],
    [
      "aws-bedrock",
      null,
      {
        settingsConfig: {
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
        templateValues: undefined,
        suggestedDefaults: undefined,
      },
    ],
  ]);
