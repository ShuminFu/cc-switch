/**
 * Claude Desktop 预设供应商配置模板
 *
 * 形态与 Claude Code 预设不同：
 * - baseUrl 是顶级字段，而不是 settingsConfig.env.ANTHROPIC_BASE_URL
 * - 模型信息以"Desktop 可见模型 ID → 上游模型"表达，
 *   对应后端 ClaudeDesktopModelRoute 的 routeId / model
 *
 * 翻译来源：src/config/claudeProviderPresets.ts（排除 OAuth 与不兼容预设）
 */
import { ProviderCategory } from "../types";
import type { PresetTheme } from "./claudeProviderPresets";
import { buildPresets } from "./presetFactory";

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

/**
 * Claude Desktop 3P fail-all 校验接受的角色名。Desktop 1.12603.1+ 起白名单
 * 纳入 fable（app.asar 内 ["sonnet","opus","haiku","fable","mythos"]，实测
 * 2026-06-13）；此前 1.6259.1 仅接受 sonnet/opus/haiku。mythos 官方未公开
 * 发布，暂不暴露给用户。所有预设工厂、表单角色下拉、后端
 * `next_catalog_safe_route_id` 都从此映射派生 routeId，避免散落硬编码。
 */
export const CLAUDE_DESKTOP_ROLE_ROUTE_IDS = {
  sonnet: "claude-sonnet-5",
  opus: "claude-opus-4-8",
  fable: "claude-fable-5",
  haiku: "claude-haiku-4-5",
} as const;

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

export const claudeDesktopProviderPresets: ClaudeDesktopProviderPreset[] =
  buildPresets<ClaudeDesktopProviderPreset>("claudeDesktop", [
    [
      "claude_desktop_official",
      null,
      {
        modelRoutes: undefined,
        theme: {
          icon: "claude",
          backgroundColor: "#D97757",
          textColor: "#FFFFFF",
        },
      },
    ],
    ["shengsuanyun"],
    ["patewayai"],
    ["qiniu"],
    ["fennoai"],
    ["zetaapi"],
    ["teamorouter"],
    ["amux"],
    ["agentplan"],
    ["byteplus"],
    ["doubaoseed"],
    ["ccsub"],
    ["subrouter", null, { endpointCandidates: undefined }],
    ["unity2-ai"],
    ["gemini-native", null, { apiFormat: "gemini_native" }],
    ["github-copilot", null, { apiFormat: "openai_chat" }],
    ["codex", null, { apiFormat: "openai_responses" }],
    ["deepseek", null, { apiKeyUrl: undefined }],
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
    ["longcat"],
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
    ["bailing"],
    ["aihubmix", null, { apiKeyField: "ANTHROPIC_API_KEY" }],
    ["cherryin"],
    ["siliconflow"],
    ["siliconflow-en"],
    ["dmxapi"],
    ["packycode"],
    ["apikey-fun"],
    ["apinebula"],
    ["atlascloud"],
    ["sudocode"],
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
    ["e-flowcode"],
    ["openrouter"],
    ["therouter"],
    ["novita-ai"],
    ["nvidia", null, { apiFormat: "openai_chat" }],
    ["pipellm"],
    ["xiaomi-mimo"],
    ["xiaomi-mimo-token-plan-china"],
  ]);
