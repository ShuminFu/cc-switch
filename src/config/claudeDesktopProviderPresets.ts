/**
 * Claude Desktop 预设供应商配置模板
 *
 * 形态与 Claude Code 预设不同：
 * - baseUrl 是顶级字段，而不是 settingsConfig.env.ANTHROPIC_BASE_URL
 * - 模型信息以"Desktop 可见模型 ID → 上游模型"表达，
 *   对应后端 ClaudeDesktopModelRoute 的 routeId / model
 *
 * 由 Claude Code 预设投影而来（REF-18，`toClaudeDesktopPreset`）：元数据、
 * baseUrl、apiFormat、OAuth 类型都取自 src/config/claudeProviderPresets.ts，
 * 模型路由由其 ANTHROPIC_DEFAULT_{SONNET,OPUS,HAIKU}_MODEL 推导。这里只保留
 * Desktop 的排序和少量真实差异（CLAUDE_DESKTOP_OVERRIDES）。
 */
import { ProviderCategory } from "../types";
import {
  providerPresets as claudeProviderPresets,
  type PresetTheme,
  type ProviderPreset,
} from "./claudeProviderPresets";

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

const passthroughRoutes = (supports1m = false): ClaudeDesktopRoutePreset[] => [
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet,
    upstreamModel: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet,
    supports1m,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus,
    upstreamModel: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus,
    supports1m,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku,
    upstreamModel: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku,
    supports1m,
  },
];

const mappedRoutes = (
  sonnet: string,
  opus: string,
  haiku: string,
  supports1m = false,
): ClaudeDesktopRoutePreset[] => [
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet,
    upstreamModel: sonnet,
    supports1m,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus,
    upstreamModel: opus,
    supports1m,
  },
  {
    routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku,
    upstreamModel: haiku,
    supports1m,
  },
];

/**
 * 非 Claude 上游模型用此工厂：route ID 使用 Claude Desktop 能通过校验的
 * Sonnet/Opus/Haiku 路由，真实品牌名只写入 labelOverride 和 upstreamModel。
 */
const brandedRoutes = (
  sonnet: string,
  opus: string,
  haiku: string,
  supports1m = false,
): ClaudeDesktopRoutePreset[] => {
  const seenUpstream = new Set<string>();
  return [
    { routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.sonnet, upstreamModel: sonnet },
    { routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.opus, upstreamModel: opus },
    { routeId: CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku, upstreamModel: haiku },
  ]
    .map(({ routeId, upstreamModel }) => ({
      routeId,
      upstreamModel,
      labelOverride: upstreamModel,
      supports1m,
    }))
    .filter((route) => {
      if (seenUpstream.has(route.upstreamModel)) {
        return false;
      }
      seenUpstream.add(route.upstreamModel);
      return true;
    });
};

/** Desktop 与 Claude Code 预设的真实差异（其余字段全部投影得到）。 */
interface ClaudeDesktopOverride {
  /** 强制路由形态；默认由三个角色模型推导 */
  routes?: "passthrough" | "mapped" | "branded";
  mode?: ClaudeDesktopProviderPreset["mode"];
  supports1m?: boolean;
  /** 显式覆盖（含 `undefined`：Desktop 不沿用 Claude Code 的字段） */
  apiKeyField?: ClaudeDesktopProviderPreset["apiKeyField"];
}

const PROXY: ClaudeDesktopOverride = { mode: "proxy" };
const ONE_M: ClaudeDesktopOverride = { supports1m: true };

/**
 * Desktop 预设列表（顺序即界面顺序）。名称必须存在于 Claude Code 预设中；
 * 未列出的 Claude Code 预设（官方登录、KAT-Coder、AWS Bedrock）在 Desktop
 * 中不可用。
 */
const CLAUDE_DESKTOP_PRESETS: [string, ClaudeDesktopOverride?][] = [
  ["Shengsuanyun"],
  ["PatewayAI", { apiKeyField: undefined }],
  ["Qiniu"],
  ["FennoAI"],
  ["ZetaAPI"],
  ["TeamoRouter"],
  ["Amux"],
  ["火山Agentplan"],
  ["BytePlus"],
  ["DouBaoSeed"],
  ["CCSub", ONE_M],
  ["SubRouter", ONE_M],
  ["Unity2.ai", ONE_M],
  ["Gemini Native"],
  ["GitHub Copilot"],
  ["Codex"],
  ["DeepSeek"],
  ["OpenCode Go"],
  ["Zhipu GLM"],
  ["Zhipu GLM en"],
  ["Baidu Qianfan Coding Plan"],
  ["Bailian", PROXY],
  ["Bailian For Coding", PROXY],
  ["Kimi"],
  ["Kimi For Coding", { routes: "passthrough", mode: "proxy" }],
  ["StepFun"],
  ["StepFun en"],
  ["ModelScope"],
  ["Longcat"],
  ["MiniMax"],
  ["MiniMax en"],
  ["BaiLing"],
  ["AiHubMix"],
  ["CherryIN"],
  ["SiliconFlow"],
  ["SiliconFlow en"],
  ["DMXAPI"],
  ["PackyCode"],
  ["APIKEY.FUN"],
  ["APINebula"],
  ["AtlasCloud", { routes: "passthrough" }],
  ["SudoCode"],
  ["ClaudeAPI"],
  ["Code0"],
  ["NekoCode"],
  ["ClaudeCN"],
  ["RunAPI"],
  ["RelaxyCode"],
  ["Cubence"],
  ["AIGoCode"],
  ["RightCode"],
  ["AICodeMirror"],
  ["CrazyRouter"],
  ["SSSAiCode"],
  ["Compshare"],
  ["Compshare Coding Plan"],
  ["Micu"],
  ["ETok.ai"],
  ["E-FlowCode"],
  ["OpenRouter", { mode: "proxy", supports1m: true }],
  ["TheRouter", { mode: "proxy", supports1m: true }],
  ["Novita AI"],
  ["Nvidia"],
  ["PIPELLM", { routes: "passthrough" }],
  ["Xiaomi MiMo"],
  ["Xiaomi MiMo Token Plan (China)"],
];

/**
 * Claude Code 预设 → Claude Desktop 预设（REF-18）。
 *
 * - 三个角色模型都为空：透传 Claude 路由（direct）
 * - 都是 `anthropic/claude-*`：映射到 Desktop 路由（direct）
 * - 其他（非 Claude 模型）：品牌路由，走本地代理（proxy）
 */
export function toClaudeDesktopPreset(
  preset: ProviderPreset,
  override: ClaudeDesktopOverride = {},
): ClaudeDesktopProviderPreset {
  const env =
    (preset.settingsConfig as { env?: Record<string, string | undefined> })
      .env ?? {};
  const sonnet = env.ANTHROPIC_DEFAULT_SONNET_MODEL ?? "";
  const opus = env.ANTHROPIC_DEFAULT_OPUS_MODEL ?? "";
  const haiku = env.ANTHROPIC_DEFAULT_HAIKU_MODEL ?? "";
  const models = [sonnet, opus, haiku];
  const routes =
    override.routes ??
    (models.every((m) => !m)
      ? "passthrough"
      : models.every((m) => m.startsWith("anthropic/claude-"))
        ? "mapped"
        : "branded");
  const supports1m = override.supports1m ?? false;
  const modelRoutes =
    routes === "passthrough"
      ? passthroughRoutes(supports1m)
      : routes === "mapped"
        ? mappedRoutes(sonnet, opus, haiku, supports1m)
        : brandedRoutes(sonnet, opus, haiku, supports1m);

  const projected: ClaudeDesktopProviderPreset = {
    name: preset.name,
    nameKey: preset.nameKey,
    websiteUrl: preset.websiteUrl,
    apiKeyUrl: preset.apiKeyUrl,
    category: preset.category,
    isPartner: preset.isPartner,
    primePartner: preset.primePartner,
    partnerPromotionKey: preset.partnerPromotionKey,
    baseUrl: env.ANTHROPIC_BASE_URL ?? "",
    apiKeyField:
      "apiKeyField" in override ? override.apiKeyField : preset.apiKeyField,
    mode: override.mode ?? (routes === "branded" ? "proxy" : "direct"),
    apiFormat: preset.apiFormat ?? "anthropic",
    modelRoutes,
    providerType: preset.providerType,
    requiresOAuth: preset.requiresOAuth,
    endpointCandidates: preset.endpointCandidates,
    theme: preset.theme,
    icon: preset.icon,
    iconColor: preset.iconColor,
  };
  // 与手写数组保持同样的形状：不出现值为 undefined 的键
  for (const key of Object.keys(projected) as (keyof typeof projected)[]) {
    if (projected[key] === undefined) delete projected[key];
  }
  return projected;
}

const claudePresetByName = new Map(
  claudeProviderPresets.map((preset) => [preset.name, preset]),
);

export const claudeDesktopProviderPresets: ClaudeDesktopProviderPreset[] = [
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
  ...CLAUDE_DESKTOP_PRESETS.map(([name, override]) => {
    const preset = claudePresetByName.get(name);
    if (!preset) {
      throw new Error(
        `Claude Desktop preset "${name}" has no Claude Code preset`,
      );
    }
    return toClaudeDesktopPreset(preset, override);
  }),
];
