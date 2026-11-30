/**
 * 预设供应商配置模板
 */
import { ProviderCategory } from "../types";
import { buildPresets } from "./presetFactory";

export interface TemplateValueConfig {
  label: string;
  placeholder: string;
  defaultValue?: string;
  editorValue: string;
}

/**
 * 预设供应商的视觉主题配置
 */
export interface PresetTheme {
  /** 图标类型：'claude' | 'codex' | 'gemini' | 'generic' */
  icon?: "claude" | "codex" | "gemini" | "generic";
  /** 背景色（选中状态），支持 Tailwind 类名或 hex 颜色 */
  backgroundColor?: string;
  /** 文字色（选中状态），支持 Tailwind 类名或 hex 颜色 */
  textColor?: string;
}

export interface ProviderPreset {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  // 新增：第三方/聚合等可单独配置获取 API Key 的链接
  apiKeyUrl?: string;
  settingsConfig: object;
  isOfficial?: boolean; // 标识是否为官方预设
  isPartner?: boolean; // 标识是否为商业合作伙伴
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string; // 合作伙伴促销信息的 i18n key
  category?: ProviderCategory; // 新增：分类
  // 新增：指定该预设所使用的 API Key 字段名（默认 ANTHROPIC_AUTH_TOKEN）
  apiKeyField?: "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";
  // 新增：模板变量定义，用于动态替换配置中的值
  templateValues?: Record<string, TemplateValueConfig>; // editorValue 存储编辑器中的实时输入值
  // 新增：请求地址候选列表（用于地址管理/测速）
  endpointCandidates?: string[];
  // 新增：视觉主题配置
  theme?: PresetTheme;
  // 图标配置
  icon?: string; // 图标名称
  iconColor?: string; // 图标颜色

  // Claude API 格式（仅 Claude 供应商使用）
  // - "anthropic" (默认): Anthropic Messages API 格式，直接透传
  // - "openai_chat": OpenAI Chat Completions 格式，需要格式转换
  // - "openai_responses": OpenAI Responses API 格式，需要格式转换
  // - "gemini_native": Gemini Native generateContent API 格式，需要格式转换
  apiFormat?:
    | "anthropic"
    | "openai_chat"
    | "openai_responses"
    | "gemini_native";

  // 供应商类型标识（用于特殊供应商检测）
  // - "github_copilot": GitHub Copilot 供应商（需要 OAuth 认证）
  // - "codex_oauth": OpenAI Codex via ChatGPT Plus/Pro 反代（需要 OAuth 认证）
  providerType?: "github_copilot" | "codex_oauth";

  // 是否需要 OAuth 认证（而非 API Key）
  requiresOAuth?: boolean;

  // 是否在 UI 中隐藏该预设（预设仍存在，仅不在列表中显示）
  hidden?: boolean;

  // 获取模型列表使用的完整 URL（覆写自动候选逻辑）
  // 缺省时后端基于 baseURL 自动尝试 /v1/models、/models 以及剥离已知兼容子路径后的变体。
  modelsUrl?: string;
}

export const providerPresets: ProviderPreset[] = buildPresets<ProviderPreset>(
  "claude",
  [
    [
      "claude_official",
      null,
      {
        settingsConfig: { env: {} },
        theme: {
          icon: "claude",
          backgroundColor: "#D97757",
          textColor: "#FFFFFF",
        },
      },
    ],
    ["shengsuanyun"],
    ["patewayai", null, { apiKeyField: "ANTHROPIC_API_KEY" }],
    ["agentplan"],
    ["byteplus"],
    [
      "doubaoseed",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL:
              "https://ark.cn-beijing.volces.com/api/compatible",
            ANTHROPIC_AUTH_TOKEN: "",
            API_TIMEOUT_MS: "3000000",
            ANTHROPIC_MODEL: "doubao-seed-2-1-pro-260628",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "doubao-seed-2-1-pro-260628",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "doubao-seed-2-1-pro-260628",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "doubao-seed-2-1-pro-260628",
          },
        },
      },
    ],
    ["ccsub"],
    ["subrouter", null, { endpointCandidates: undefined }],
    ["unity2-ai"],
    ["qiniu"],
    ["fennoai"],
    ["zetaapi"],
    ["teamorouter"],
    ["amux"],
    ["gemini-native", null, { apiFormat: "gemini_native" }],
    [
      "deepseek",
      null,
      { apiKeyUrl: undefined, modelsUrl: "https://api.deepseek.com/models" },
    ],
    ["opencode-go", null, { apiFormat: "openai_chat" }],
    ["zhipu-glm"],
    ["zhipu-glm-en"],
    ["baidu-qianfan-coding-plan"],
    ["bailian"],
    ["bailian-for-coding"],
    ["kimi"],
    ["kimi-for-coding"],
    ["stepfun"],
    ["stepfun-en"],
    ["modelscope"],
    [
      "kat-coder",
      null,
      {
        templateValues: {
          ENDPOINT_ID: {
            label: "Vanchin Endpoint ID",
            placeholder: "ep-xxx-xxx",
            defaultValue: "",
            editorValue: "",
          },
        },
      },
    ],
    [
      "longcat",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.longcat.chat/anthropic",
            ANTHROPIC_AUTH_TOKEN: "",
            ANTHROPIC_MODEL: "LongCat-2.0",
            ANTHROPIC_SMALL_FAST_MODEL: "LongCat-2.0",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "LongCat-2.0",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "LongCat-2.0",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "LongCat-2.0",
            CLAUDE_CODE_MAX_OUTPUT_TOKENS: "131072",
            CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
          },
        },
      },
    ],
    [
      "minimax",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.minimaxi.com/anthropic",
            ANTHROPIC_AUTH_TOKEN: "",
            API_TIMEOUT_MS: "3000000",
            CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
            ANTHROPIC_MODEL: "MiniMax-M2.7",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "MiniMax-M2.7",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "MiniMax-M2.7",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "MiniMax-M2.7",
          },
        },
        theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" },
      },
    ],
    [
      "minimax-en",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.minimax.io/anthropic",
            ANTHROPIC_AUTH_TOKEN: "",
            API_TIMEOUT_MS: "3000000",
            CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
            ANTHROPIC_MODEL: "MiniMax-M2.7",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "MiniMax-M2.7",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "MiniMax-M2.7",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "MiniMax-M2.7",
          },
        },
        theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" },
      },
    ],
    ["bailing"],
    ["aihubmix", null, { apiKeyField: "ANTHROPIC_API_KEY" }],
    ["cherryin"],
    ["siliconflow"],
    ["siliconflow-en"],
    ["dmxapi"],
    ["packycode"],
    [
      "apikey-fun",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.apikey.fun",
            ANTHROPIC_AUTH_TOKEN: "",
            CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
          },
        },
      },
    ],
    [
      "apinebula",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://apinebula.com",
            ANTHROPIC_AUTH_TOKEN: "",
            CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
          },
        },
      },
    ],
    ["atlascloud"],
    [
      "sudocode",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.sudocode.chat",
            ANTHROPIC_AUTH_TOKEN: "",
            API_TIMEOUT_MS: "300000",
          },
        },
      },
    ],
    ["claudeapi"],
    ["code0"],
    ["nekocode"],
    ["claudecn"],
    ["runapi"],
    ["relaxycode"],
    ["cubence"],
    ["aigocode"],
    ["rightcode"],
    ["aicodemirror"],
    ["crazyrouter"],
    ["sssaicode"],
    ["compshare"],
    ["compshare-coding-plan"],
    ["micu"],
    ["etok-ai", null, { endpointCandidates: undefined }],
    [
      "e-flowcode",
      null,
      {
        settingsConfig: {
          effortLevel: "high",
          env: {
            ANTHROPIC_AUTH_TOKEN: "",
            ANTHROPIC_BASE_URL: "https://e-flowcode.cc",
          },
          enabledPlugins: { "superpowers@superpowers-marketplace": true },
          includeCoAuthoredBy: false,
          ENABLE_TOOL_SEARCH: true,
          skipWebFetchPreflight: true,
        },
      },
    ],
    ["openrouter"],
    [
      "therouter",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.therouter.ai",
            ANTHROPIC_AUTH_TOKEN: "",
            ANTHROPIC_API_KEY: "",
            ANTHROPIC_MODEL: "anthropic/claude-sonnet-5",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "anthropic/claude-haiku-4.5",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "anthropic/claude-sonnet-5",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "anthropic/claude-opus-4.8",
          },
        },
      },
    ],
    ["novita-ai"],
    [
      "github-copilot",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.githubcopilot.com",
            ANTHROPIC_MODEL: "claude-sonnet-5",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-haiku-4.5",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet-5",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-sonnet-5",
          },
        },
        apiFormat: "openai_chat",
      },
    ],
    [
      "codex",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://chatgpt.com/backend-api/codex",
            ANTHROPIC_MODEL: "gpt-5.6",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "gpt-5.6-luna",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "gpt-5.6",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "gpt-5.6",
            CLAUDE_CODE_MAX_CONTEXT_TOKENS: "372000",
            CLAUDE_CODE_AUTO_COMPACT_WINDOW: "372000",
          },
        },
        apiFormat: "openai_responses",
      },
    ],
    ["nvidia", null, { apiFormat: "openai_chat" }],
    [
      "pipellm",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://cc-api.pipellm.ai",
            ANTHROPIC_AUTH_TOKEN: "",
            ANTHROPIC_MODEL: "claude-opus-4-8",
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-haiku-4-5-20251001",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet-5",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-opus-4-8",
          },
          includeCoAuthoredBy: false,
        },
      },
    ],
    ["xiaomi-mimo"],
    ["xiaomi-mimo-token-plan-china"],
    [
      "aws_bedrock_aksk",
      null,
      {
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL:
              "https://bedrock-runtime.${AWS_REGION}.amazonaws.com",
            AWS_ACCESS_KEY_ID: "${AWS_ACCESS_KEY_ID}",
            AWS_SECRET_ACCESS_KEY: "${AWS_SECRET_ACCESS_KEY}",
            AWS_REGION: "${AWS_REGION}",
            ANTHROPIC_MODEL: "global.anthropic.claude-opus-4-8",
            ANTHROPIC_DEFAULT_HAIKU_MODEL:
              "global.anthropic.claude-haiku-4-5-20251001-v1:0",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "global.anthropic.claude-sonnet-5",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "global.anthropic.claude-opus-4-8",
            CLAUDE_CODE_USE_BEDROCK: "1",
          },
        },
        templateValues: {
          AWS_REGION: {
            label: "AWS Region",
            placeholder: "us-west-2",
            editorValue: "us-west-2",
          },
          AWS_ACCESS_KEY_ID: {
            label: "Access Key ID",
            placeholder: "AKIA...",
            editorValue: "",
          },
          AWS_SECRET_ACCESS_KEY: {
            label: "Secret Access Key",
            placeholder: "your-secret-key",
            editorValue: "",
          },
        },
      },
    ],
    [
      "aws_bedrock_api_key",
      null,
      {
        settingsConfig: {
          apiKey: "",
          env: {
            ANTHROPIC_BASE_URL:
              "https://bedrock-runtime.${AWS_REGION}.amazonaws.com",
            AWS_REGION: "${AWS_REGION}",
            ANTHROPIC_MODEL: "global.anthropic.claude-opus-4-8",
            ANTHROPIC_DEFAULT_HAIKU_MODEL:
              "global.anthropic.claude-haiku-4-5-20251001-v1:0",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "global.anthropic.claude-sonnet-5",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "global.anthropic.claude-opus-4-8",
            CLAUDE_CODE_USE_BEDROCK: "1",
          },
        },
        templateValues: {
          AWS_REGION: {
            label: "AWS Region",
            placeholder: "us-west-2",
            editorValue: "us-west-2",
          },
        },
      },
    ],
  ],
);
