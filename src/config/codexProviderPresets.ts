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
import { generateThirdPartyAuth, presetList } from "./vendors/projections";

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

export const codexProviderPresets: CodexProviderPreset[] =
  presetList<CodexProviderPreset>("codex", [
    {
      name: "OpenAI Official",
      websiteUrl: "https://chatgpt.com/codex",
      isOfficial: true,
      category: "official",
      auth: {},
      config: ``,
      theme: {
        icon: "codex",
        backgroundColor: "#1F2937", // gray-800
        textColor: "#FFFFFF",
      },
      icon: "openai",
      iconColor: "#00A67E",
    },
    "Shengsuanyun",
    "PatewayAI",
    "火山Agentplan",
    "BytePlus",
    // 火山方舟主数据面 /api/v3 原生支持 Responses API（/api/v3/responses），无需路由接管转换
    // 无官方 catalog：合成 MiMo 式（shell_command 编辑、不发 freeform apply_patch），
    // 让 Codex 直连显示模型并避免 custom 工具被网关拒绝
    "DouBaoSeed",
    "CCSub",
    "SubRouter",
    "Unity2.ai",
    "Qiniu",
    "FennoAI",
    "ZetaAPI",
    "TeamoRouter",
    "Amux",
    "Code0",
    "NekoCode",
    {
      name: "Azure OpenAI",
      websiteUrl:
        "https://learn.microsoft.com/en-us/azure/ai-foundry/openai/how-to/codex",
      category: "third_party",
      isOfficial: true,
      auth: generateThirdPartyAuth(""),
      config: `model_provider = "custom"
model = "gpt-5.5"
model_reasoning_effort = "high"
disable_response_storage = true

[model_providers.custom]
name = "Azure OpenAI"
base_url = "https://YOUR_RESOURCE_NAME.openai.azure.com/openai"
env_key = "OPENAI_API_KEY"
query_params = { "api-version" = "2025-04-01-preview" }
wire_api = "responses"
requires_openai_auth = true`,
      endpointCandidates: [
        "https://YOUR_RESOURCE_NAME.openai.azure.com/openai",
      ],
      theme: {
        icon: "codex",
        backgroundColor: "#0078D4",
        textColor: "#FFFFFF",
      },
      icon: "azure",
      iconColor: "#0078D4",
    },
    "DeepSeek",
    "Zhipu GLM",
    "Zhipu GLM en",
    "Baidu Qianfan Coding Plan",
    // 阿里百炼 DashScope 原生支持 OpenAI Responses API（/compatible-mode/v1/responses，同一 base_url），无需路由接管转换
    // 无官方 catalog：合成 MiMo 式（shell_command 编辑、不发 freeform apply_patch）
    "Bailian",
    "Kimi",
    "Kimi For Coding",
    "StepFun",
    "StepFun en",
    "ModelScope",
    // 美团 LongCat 官方 Codex 文档用 wire_api=responses 对自家 base_url，原生 Responses，无需路由接管转换
    // 无官方 catalog：合成 MiMo 式（shell_command 编辑、不发 freeform apply_patch）。
    // 注：LongCat 的 /responses 工具类型契约文档化程度最低，建议真机冒烟一次
    "Longcat",
    // MiniMax 官方 API 参考已列 /v1/responses 为正式端点（CN/intl 双区，POST /v1/responses），原生 Responses，无需路由接管转换
    // 官方 Codex catalog（platform.minimaxi.com/docs/token-plan/codex-cli）：
    // shell_command 编辑、并行工具、文本+图像，不声明 freeform apply_patch
    "MiniMax",
    // MiniMax 官方 API 参考已列 /v1/responses 为正式端点（CN/intl 双区，POST /v1/responses），原生 Responses，无需路由接管转换
    // 官方 Codex catalog（platform.minimax.io/docs/token-plan/codex）：
    // shell_command 编辑、并行工具、文本+图像，不声明 freeform apply_patch
    "MiniMax en",
    "BaiLing",
    // 小米 MiMo 官方 Codex 文档已声明原生支持 Responses API（wire_api=responses 对自家 base_url），无需路由接管转换
    // 官方 Codex catalog（mimo.mi.com/.../codex-configuration）：
    // shell_command 编辑、不声明 freeform apply_patch
    "Xiaomi MiMo",
    // 小米 MiMo 官方 Codex 文档已声明原生支持 Responses API（wire_api=responses 对自家 base_url），无需路由接管转换
    // 官方 Codex catalog（mimo.mi.com/.../codex-configuration）：
    // shell_command 编辑、不声明 freeform apply_patch
    "Xiaomi MiMo Token Plan (China)",
    "SiliconFlow",
    "SiliconFlow en",
    "Novita AI",
    "Nvidia",
    "OpenCode Go",
    "AiHubMix",
    "CherryIN",
    "DMXAPI",
    "PackyCode",
    "APIKEY.FUN",
    "APINebula",
    "AtlasCloud",
    "SudoCode",
    "ClaudeCN",
    "RunAPI",
    "RelaxyCode",
    "Cubence",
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
    "PIPELLM",
    "OpenRouter",
    "TheRouter",
  ]);
