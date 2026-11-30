/**
 * Codex 预设供应商配置模板
 */
import { ProviderCategory } from "../types";
import type {
  CodexApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "../types";
import type { PresetTheme } from "./claudeProviderPresets";
import { buildPresets } from "./presetFactory";

export interface CodexProviderPreset {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  // 第三方供应商可提供单独的获取 API Key 链接
  apiKeyUrl?: string;
  auth: Record<string, unknown>; // 将写入 ~/.codex/auth.json
  config: string; // 将写入 ~/.codex/config.toml（TOML 字符串）
  isOfficial?: boolean; // 标识是否为官方预设
  isPartner?: boolean; // 标识是否为商业合作伙伴
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string; // 合作伙伴促销信息的 i18n key
  category?: ProviderCategory; // 新增：分类
  isCustomTemplate?: boolean; // 标识是否为自定义模板
  // 新增：请求地址候选列表（用于地址管理/测速）
  endpointCandidates?: string[];
  // 新增：视觉主题配置
  theme?: PresetTheme;
  // 图标配置
  icon?: string; // 图标名称
  iconColor?: string; // 图标颜色
  // Codex API 格式
  apiFormat?: CodexApiFormat;
  // Codex Chat 本地路由模式下的模型目录
  modelCatalog?: CodexCatalogModel[];
  // Codex Responses -> Chat Completions reasoning capability defaults
  codexChatReasoning?: CodexChatReasoning;
  // Session-based prompt-cache routing override for Chat Completions upstreams
  promptCacheRouting?: PromptCacheRoutingMode;
}

/**
 * 生成第三方供应商的 auth.json
 */
export function generateThirdPartyAuth(apiKey: string): {
  OPENAI_API_KEY: string;
} {
  return {
    OPENAI_API_KEY: apiKey || "",
  };
}

/**
 * 生成第三方供应商的 config.toml
 */
export function generateThirdPartyConfig(
  providerName: string,
  baseUrl: string,
  modelName = "gpt-5.5",
): string {
  const tomlString = (value: string) => JSON.stringify(value);

  return `model_provider = "custom"
model = ${tomlString(modelName)}
model_reasoning_effort = "high"
disable_response_storage = true

[model_providers.custom]
name = ${tomlString(providerName)}
base_url = ${tomlString(baseUrl)}
wire_api = "responses"
requires_openai_auth = true`;
}

export const codexProviderPresets: CodexProviderPreset[] =
  buildPresets<CodexProviderPreset>("codex", [
    [
      "openai_official",
      null,
      {
        auth: {},
        config: "",
        theme: {
          icon: "codex",
          backgroundColor: "#1F2937",
          textColor: "#FFFFFF",
        },
      },
    ],
    ["shengsuanyun"],
    ["patewayai"],
    ["agentplan", null, { apiFormat: "openai_chat" }],
    ["byteplus", null, { apiFormat: "openai_chat" }],
    ["doubaoseed", null, { apiFormat: "openai_responses" }],
    ["ccsub"],
    ["subrouter"],
    ["unity2-ai", { cu: "https://api.unity2.ai" }],
    ["qiniu", { cu: "https://api.qnaigc.com/bypass/openai/v1" }],
    ["fennoai", { cu: "https://api.fenno.ai" }],
    ["zetaapi"],
    ["teamorouter"],
    ["amux"],
    ["code0"],
    ["nekocode"],
    [
      "azure_openai",
      null,
      {
        config:
          'model_provider = "custom"\nmodel = "gpt-5.5"\nmodel_reasoning_effort = "high"\ndisable_response_storage = true\n\n[model_providers.custom]\nname = "Azure OpenAI"\nbase_url = "https://YOUR_RESOURCE_NAME.openai.azure.com/openai"\nenv_key = "OPENAI_API_KEY"\nquery_params = { "api-version" = "2025-04-01-preview" }\nwire_api = "responses"\nrequires_openai_auth = true',
        endpointCandidates: [
          "https://YOUR_RESOURCE_NAME.openai.azure.com/openai",
        ],
        theme: {
          icon: "codex",
          backgroundColor: "#0078D4",
          textColor: "#FFFFFF",
        },
      },
    ],
    [
      "deepseek",
      null,
      {
        apiFormat: "openai_chat",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: true,
          thinkingParam: "thinking",
          effortParam: "reasoning_effort",
          effortValueMode: "deepseek",
          outputFormat: "reasoning_content",
        },
      },
    ],
    [
      "zhipu-glm",
      null,
      {
        apiFormat: "openai_chat",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: false,
          thinkingParam: "thinking",
          effortParam: "none",
          outputFormat: "reasoning_content",
        },
      },
    ],
    [
      "zhipu-glm-en",
      null,
      {
        apiFormat: "openai_chat",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: false,
          thinkingParam: "thinking",
          effortParam: "none",
          outputFormat: "reasoning_content",
        },
      },
    ],
    ["baidu-qianfan-coding-plan", null, { apiFormat: "openai_chat" }],
    [
      "bailian",
      null,
      {
        apiKeyUrl: "https://bailian.console.aliyun.com/#/api-key",
        apiFormat: "openai_responses",
      },
    ],
    [
      "kimi",
      null,
      {
        apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
        apiFormat: "openai_chat",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: false,
          thinkingParam: "thinking",
          effortParam: "none",
          outputFormat: "reasoning_content",
        },
      },
    ],
    [
      "kimi-for-coding",
      null,
      {
        apiKeyUrl: "https://www.kimi.com/code/?aff=cc-switch",
        apiFormat: "openai_chat",
        promptCacheRouting: "enabled",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: false,
          thinkingParam: "thinking",
          effortParam: "none",
          outputFormat: "reasoning_content",
        },
      },
    ],
    ["stepfun", null, { apiFormat: "openai_chat" }],
    ["stepfun-en", null, { apiFormat: "openai_chat" }],
    [
      "modelscope",
      null,
      {
        apiKeyUrl: "https://modelscope.cn/my/myaccesstoken",
        apiFormat: "openai_chat",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: false,
          thinkingParam: "thinking",
          effortParam: "none",
          outputFormat: "reasoning_content",
        },
      },
    ],
    ["longcat", null, { apiFormat: "openai_responses" }],
    [
      "minimax",
      null,
      {
        apiFormat: "openai_responses",
        modelCatalog: [
          {
            model: "MiniMax-M3",
            displayName: "MiniMax-M3",
            contextWindow: 1000000,
            supportsParallelToolCalls: true,
            inputModalities: ["text", "image"],
            baseInstructions:
              "You are Codex, a coding agent based on MiniMax-M3. You and the user share the same workspace and collaborate to achieve the user's goals.",
          },
        ],
        theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" },
      },
    ],
    [
      "minimax-en",
      null,
      {
        apiFormat: "openai_responses",
        modelCatalog: [
          {
            model: "MiniMax-M3",
            displayName: "MiniMax-M3",
            contextWindow: 1000000,
            supportsParallelToolCalls: true,
            inputModalities: ["text", "image"],
            baseInstructions:
              "You are Codex, a coding agent based on MiniMax-M3. You and the user share the same workspace and collaborate to achieve the user's goals.",
          },
        ],
        theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" },
      },
    ],
    [
      "bailing",
      { cu: "https://api.tbox.cn/api/llm/v1" },
      { apiKeyUrl: "https://ling.tbox.cn/open", apiFormat: "openai_chat" },
    ],
    [
      "xiaomi-mimo",
      null,
      {
        apiFormat: "openai_responses",
        modelCatalog: [
          {
            model: "mimo-v2.5-pro",
            displayName: "MiMo V2.5 Pro",
            contextWindow: 1048576,
            inputModalities: ["text"],
            baseInstructions:
              "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
          },
          {
            model: "mimo-v2.5",
            displayName: "MiMo V2.5",
            contextWindow: 1048576,
            inputModalities: ["text", "image"],
            baseInstructions:
              "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
          },
        ],
      },
    ],
    [
      "xiaomi-mimo-token-plan-china",
      null,
      {
        apiFormat: "openai_responses",
        modelCatalog: [
          {
            model: "mimo-v2.5-pro",
            displayName: "MiMo V2.5 Pro",
            contextWindow: 1048576,
            inputModalities: ["text"],
            baseInstructions:
              "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
          },
          {
            model: "mimo-v2.5",
            displayName: "MiMo V2.5",
            contextWindow: 1048576,
            inputModalities: ["text", "image"],
            baseInstructions:
              "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
          },
        ],
      },
    ],
    ["siliconflow", null, { apiFormat: "openai_chat" }],
    ["siliconflow-en", null, { apiFormat: "openai_chat" }],
    [
      "novita-ai",
      { cu: "https://api.novita.ai/openai/v1" },
      {
        apiFormat: "openai_chat",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: false,
          thinkingParam: "thinking",
          effortParam: "none",
          outputFormat: "reasoning_content",
        },
      },
    ],
    [
      "nvidia",
      null,
      {
        apiFormat: "openai_chat",
        codexChatReasoning: {
          supportsThinking: true,
          supportsEffort: false,
          thinkingParam: "thinking",
          effortParam: "none",
          outputFormat: "reasoning_content",
        },
      },
    ],
    [
      "opencode-go",
      null,
      {
        apiFormat: "openai_chat",
        modelCatalog: [
          { model: "glm-5.2", displayName: "GLM 5.2", contextWindow: 204800 },
          { model: "glm-5.1", displayName: "GLM 5.1", contextWindow: 204800 },
          {
            model: "kimi-k2.7-code",
            displayName: "Kimi K2.7 Code",
            contextWindow: 262144,
          },
          { model: "deepseek-v4-pro", displayName: "DeepSeek V4 Pro" },
          { model: "deepseek-v4-flash", displayName: "DeepSeek V4 Flash" },
          {
            model: "mimo-v2.5-pro",
            displayName: "MiMo V2.5 Pro",
            contextWindow: 1048576,
          },
        ],
      },
    ],
    [
      "aihubmix",
      null,
      { apiKeyUrl: undefined, icon: undefined, iconColor: undefined },
    ],
    ["cherryin"],
    ["dmxapi", null, { apiKeyUrl: undefined }],
    ["packycode"],
    [
      "apikey-fun",
      null,
      {
        config:
          'model_provider = "custom"\nmodel = "gpt-5.5"\nreview_model = "gpt-5.5"\nmodel_reasoning_effort = "high"\ndisable_response_storage = true\n\n[model_providers.custom]\nname = "APIKEY.FUN"\nbase_url = "https://api.apikey.fun/v1"\nwire_api = "responses"\nrequires_openai_auth = true',
        endpointCandidates: [
          "https://api.apikey.fun/v1",
          "https://slb.apikey.fun/v1",
        ],
        apiFormat: "openai_responses",
      },
    ],
    [
      "apinebula",
      null,
      {
        config:
          'model_provider = "custom"\nmodel = "gpt-5.5"\nreview_model = "gpt-5.5"\nmodel_reasoning_effort = "high"\ndisable_response_storage = true\n\n[model_providers.custom]\nname = "APINebula"\nbase_url = "https://apinebula.com/v1"\nwire_api = "responses"\nrequires_openai_auth = true',
        endpointCandidates: ["https://apinebula.com/v1"],
        apiFormat: "openai_responses",
      },
    ],
    [
      "atlascloud",
      null,
      {
        config:
          'model_provider = "custom"\nmodel = "zai-org/glm-5.1"\ndisable_response_storage = true\n\n[model_providers.custom]\nname = "AtlasCloud"\nbase_url = "https://api.atlascloud.ai/v1"\nwire_api = "responses"\nrequires_openai_auth = true',
        endpointCandidates: ["https://api.atlascloud.ai/v1"],
        apiFormat: "openai_chat",
        modelCatalog: [
          {
            model: "zai-org/glm-5.1",
            displayName: "GLM 5.1",
            contextWindow: 200000,
          },
        ],
      },
    ],
    [
      "sudocode",
      null,
      {
        config:
          'model_provider = "custom"\nmodel = "gpt-5.6-sol"\nreview_model = "gpt-5.6-sol"\nmodel_reasoning_effort = "high"\ndisable_response_storage = true\n\n[model_providers.custom]\nname = "SudoCode"\nbase_url = "https://api.sudocode.chat/v1"\nwire_api = "responses"\nrequires_openai_auth = true',
        endpointCandidates: ["https://api.sudocode.chat/v1"],
        apiFormat: "openai_responses",
      },
    ],
    ["claudecn", { cu: "https://claudecn.top/v1" }],
    ["runapi", { cu: "https://runapi.co/v1" }],
    ["relaxycode"],
    ["cubence"],
    ["aigocode"],
    ["rightcode"],
    [
      "aicodemirror",
      { cu: "https://api.aicodemirror.com/api/codex/backend-api/codex" },
      { category: undefined },
    ],
    ["crazyrouter", null, { category: undefined }],
    ["sssaicode"],
    ["compshare"],
    ["compshare-coding-plan"],
    ["micu"],
    ["etok-ai"],
    [
      "e-flowcode",
      null,
      {
        config:
          'model_provider = "custom"\nmodel = "gpt-5.5"\nmodel_reasoning_effort = "high"\ndisable_response_storage = true\npersonality = "pragmatic"\n\n[model_providers.custom]\nname = "E-FlowCode"\nbase_url = "https://e-flowcode.cc/v1"\nwire_api = "responses"\nrequires_openai_auth = true\nmodel_context_window = 1000000\nmodel_auto_compact_token_limit = 9000000',
        endpointCandidates: ["https://e-flowcode.cc/v1"],
      },
    ],
    [
      "pipellm",
      null,
      {
        config:
          'model_provider = "custom"\nmodel = "gpt-5.5"\nmodel_reasoning_effort = "medium"\ndisable_response_storage = true\n\n[model_providers.custom]\nname = "PIPELLM"\nwire_api = "responses"\nrequires_openai_auth = true\nbase_url = "https://cc-api.pipellm.ai/v1"',
        endpointCandidates: ["https://cc-api.pipellm.ai/v1"],
      },
    ],
    ["openrouter"],
    ["therouter"],
  ]);
