/**
 * 预设供应商配置模板
 */
import { ProviderCategory } from "../types";
import { presetList } from "./vendors/projections";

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

export const providerPresets: ProviderPreset[] = presetList<ProviderPreset>(
  "claude",
  [
    {
      name: "Claude Official",
      websiteUrl: "https://www.anthropic.com/claude-code",
      settingsConfig: {
        env: {},
      },
      isOfficial: true, // 明确标识为官方预设
      category: "official",
      theme: {
        icon: "claude",
        backgroundColor: "#D97757",
        textColor: "#FFFFFF",
      },
      icon: "anthropic",
      iconColor: "#D4915D",
    },
    "Shengsuanyun",
    "PatewayAI",
    "火山Agentplan",
    "BytePlus",
    "DouBaoSeed",
    "CCSub",
    "SubRouter",
    "Unity2.ai",
    "Qiniu",
    "FennoAI",
    "ZetaAPI",
    "TeamoRouter",
    "Amux",
    "Gemini Native",
    // Anthropic 兼容层挂在 /anthropic 子路径；/models 是根上独立端点
    "DeepSeek",
    "OpenCode Go",
    "Zhipu GLM",
    "Zhipu GLM en",
    "Baidu Qianfan Coding Plan",
    "Bailian",
    "Bailian For Coding",
    "Kimi",
    // CLAUDE_CODE_MAX_CONTEXT_TOKENS 只对非 claude- 前缀模型 id 生效，
    // 必须显式路由端点别名 kimi-for-coding（与 codex/hermes/opencode 预设一致）
    // 双键钉 256K：压缩窗口=min(模型窗口,值)，与窗口同值时行为等价于不设，
    // 但显式钉住可屏蔽远程实验下发的更小压缩点；调整直接改 JSON，不出表单字段
    "Kimi For Coding",
    "StepFun",
    "StepFun en",
    "ModelScope",
    "KAT-Coder",
    "Longcat",
    "MiniMax",
    "MiniMax en",
    "BaiLing",
    // 说明：该供应商使用 ANTHROPIC_API_KEY（而非 ANTHROPIC_AUTH_TOKEN）
    // 请求地址候选（用于地址管理/测速），用户可自行选择/覆盖
    "AiHubMix",
    "CherryIN",
    "SiliconFlow",
    "SiliconFlow en",
    // 请求地址候选（用于地址管理/测速），用户可自行选择/覆盖
    "DMXAPI",
    // 请求地址候选（用于地址管理/测速）
    "PackyCode",
    "APIKEY.FUN",
    "APINebula",
    "AtlasCloud",
    "SudoCode",
    "ClaudeAPI",
    "Code0",
    "NekoCode",
    "ClaudeCN",
    "RunAPI",
    "RelaxyCode",
    "Cubence",
    // 请求地址候选（用于地址管理/测速）
    "AIGoCode",
    "RightCode",
    "AICodeMirror",
    "CrazyRouter",
    "SSSAiCode",
    "Compshare",
    "Compshare Coding Plan",
    "Micu",
    "ETok.ai",
    "E-FlowCode",
    "OpenRouter",
    "TheRouter",
    "Novita AI",
    "GitHub Copilot",
    // base_url 由代理后端强制重写为 chatgpt.com/backend-api/codex
    // 用户无需配置
    // Claude Code falls back to a 200K context window for unrecognized
    // non-Claude model ids. The ChatGPT Codex backend catalogs gpt-5.6
    // at a 372K window with a ~353K effective budget (openai/codex#31860),
    // not the 1.05M API window. Pin both knobs: the compact window equals
    // min(model window, value), so matching the window is behavior-neutral
    // today but shields the compact trigger from remote-config experiments.
    // Tweak these directly in the JSON editor; no form fields on purpose.
    "Codex",
    "Nvidia",
    "PIPELLM",
    "Xiaomi MiMo",
    "Xiaomi MiMo Token Plan (China)",
    {
      name: "AWS Bedrock (AKSK)",
      websiteUrl: "https://aws.amazon.com/bedrock/",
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
      category: "cloud_provider",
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
      icon: "aws",
      iconColor: "#FF9900",
    },
    {
      name: "AWS Bedrock (API Key)",
      websiteUrl: "https://aws.amazon.com/bedrock/",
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
      category: "cloud_provider",
      templateValues: {
        AWS_REGION: {
          label: "AWS Region",
          placeholder: "us-west-2",
          editorValue: "us-west-2",
        },
      },
      icon: "aws",
      iconColor: "#FF9900",
    },
  ],
);
