/**
 * Claude Desktop 预设供应商配置模板
 *
 * 形态与 Claude Code 预设不同：
 * - baseUrl 是顶级字段，而不是 settingsConfig.env.ANTHROPIC_BASE_URL
 * - 模型信息以"Desktop 可见模型 ID → 上游模型"表达，
 *   对应后端 ClaudeDesktopModelRoute 的 routeId / model
 *
 * 由 Claude Code 预设投影而来（REF-18，`toClaudeDesktopPreset`）：元数据、
 * baseUrl、apiFormat、OAuth 类型都取自供应商注册表投影出的 Claude Code 预设，
 * 模型路由由其 ANTHROPIC_DEFAULT_{SONNET,OPUS,HAIKU}_MODEL 推导。真实差异
 * （路由形态、proxy 模式、1M 上下文）写在注册表条目的 `defaults.claudeDesktop`。
 * 这里只保留 Desktop 的排序。
 */
import { ProviderCategory } from "../types";
import type { PresetTheme } from "./claudeProviderPresets";
import {
  CLAUDE_DESKTOP_ROLE_ROUTE_IDS,
  presetList,
} from "./vendors/projections";

export {
  CLAUDE_DESKTOP_ROLE_ROUTE_IDS,
  toClaudeDesktopPreset,
} from "./vendors/projections";

export type ClaudeDesktopApiFormat =
  | "anthropic"
  | "openai_chat"
  | "openai_responses"
  | "gemini_native";

export interface ClaudeDesktopRoutePreset {
  routeId: string;
  upstreamModel: string;
  labelOverride?: string;
  supports1m: boolean;
}

export type ClaudeDesktopRoleId = keyof typeof CLAUDE_DESKTOP_ROLE_ROUTE_IDS;

export interface ClaudeDesktopProviderPreset {
  name: string;
  nameKey?: string;
  websiteUrl: string;
  apiKeyUrl?: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string;

  baseUrl: string;
  apiKeyField?: "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";

  mode: "direct" | "proxy";
  apiFormat?: ClaudeDesktopApiFormat;
  modelRoutes?: ClaudeDesktopRoutePreset[];
  providerType?: "github_copilot" | "codex_oauth";
  requiresOAuth?: boolean;

  endpointCandidates?: string[];
  theme?: PresetTheme;
  icon?: string;
  iconColor?: string;
}

/**
 * Desktop 预设列表（顺序即界面顺序）。名称是注册表供应商；未列出的 Claude Code
 * 预设（官方登录、KAT-Coder、AWS Bedrock）在 Desktop 中不可用（注册表 `apps`）。
 */
export const claudeDesktopProviderPresets: ClaudeDesktopProviderPreset[] =
  presetList<ClaudeDesktopProviderPreset>("claudeDesktop", [
    {
      name: "Claude Desktop Official",
      websiteUrl: "https://claude.ai/download",
      category: "official",
      baseUrl: "",
      mode: "direct",
      apiFormat: "anthropic",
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
    "Qiniu",
    "FennoAI",
    "ZetaAPI",
    "TeamoRouter",
    "Amux",
    "火山Agentplan",
    "BytePlus",
    "DouBaoSeed",
    "CCSub",
    "SubRouter",
    "Unity2.ai",
    "Gemini Native",
    "GitHub Copilot",
    "Codex",
    "DeepSeek",
    "OpenCode Go",
    "Zhipu GLM",
    "Zhipu GLM en",
    "Baidu Qianfan Coding Plan",
    "Bailian",
    "Bailian For Coding",
    "Kimi",
    "Kimi For Coding",
    "StepFun",
    "StepFun en",
    "ModelScope",
    "Longcat",
    "MiniMax",
    "MiniMax en",
    "BaiLing",
    "AiHubMix",
    "CherryIN",
    "SiliconFlow",
    "SiliconFlow en",
    "DMXAPI",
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
    "Nvidia",
    "PIPELLM",
    "Xiaomi MiMo",
    "Xiaomi MiMo Token Plan (China)",
  ]);
