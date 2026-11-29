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
import {
  buildClaudeDesktopPreset,
  VENDORS,
  type AppPresetFields,
  vendorBaseUrl,
  type VendorMeta,
} from "./vendors";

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
  opus = sonnet,
  haiku = sonnet,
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

/** Fields of a Claude Desktop preset template (CCS-212). */
type DesktopPresetOptions = Partial<
  Omit<AppPresetFields<ClaudeDesktopProviderPreset>, "baseUrl">
> & {
  /** Defaults to the vendor's base URL. */
  baseUrl?: string;
  /** Defaults to {@link passthroughRoutes}. */
  routes?: ClaudeDesktopRoutePreset[];
};

/**
 * Claude Desktop provider at `baseUrl`. The Anthropic API format is the
 * default; the mode defaults to `proxy` when a route renames the upstream
 * model ({@link brandedRoutes}) and to `direct` otherwise.
 */
function desktopPreset(
  vendor: VendorMeta,
  {
    baseUrl = vendorBaseUrl(vendor),
    routes = passthroughRoutes(),
    ...fields
  }: DesktopPresetOptions = {},
): ClaudeDesktopProviderPreset {
  const branded = routes.some((route) => route.labelOverride !== undefined);
  return buildClaudeDesktopPreset(vendor, {
    baseUrl,
    mode: branded ? "proxy" : "direct",
    apiFormat: "anthropic",
    modelRoutes: routes,
    ...fields,
  });
}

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
  desktopPreset(VENDORS.shengsuanyun, {
    routes: mappedRoutes(
      "anthropic/claude-sonnet-5",
      "anthropic/claude-opus-4.8",
      "anthropic/claude-haiku-4.5",
    ),
  }),
  desktopPreset(VENDORS.patewayai),
  desktopPreset(VENDORS.qiniu, {
    endpointCandidates: ["https://api.qnaigc.com", "https://api.modelink.ai"],
  }),
  desktopPreset(VENDORS.fennoai),
  desktopPreset(VENDORS.zetaapi),
  desktopPreset(VENDORS.teamorouter),
  desktopPreset(VENDORS.amux),
  desktopPreset(VENDORS.huoshan, { routes: brandedRoutes("ark-code-latest") }),
  desktopPreset(VENDORS.byteplus, { routes: brandedRoutes("ark-code-latest") }),
  desktopPreset(VENDORS.doubaoseed, {
    routes: brandedRoutes("doubao-seed-2-1-pro-260628"),
  }),
  desktopPreset(VENDORS.ccsub, { routes: passthroughRoutes(true) }),
  desktopPreset(VENDORS.subrouter, { routes: passthroughRoutes(true) }),
  desktopPreset(VENDORS.unity2Ai, { routes: passthroughRoutes(true) }),
  desktopPreset(VENDORS.geminiNative, {
    apiFormat: "gemini_native",
    routes: brandedRoutes("gemini-3.5-flash"),
    apiKeyField: "ANTHROPIC_API_KEY",
  }),
  desktopPreset(VENDORS.githubCopilot, {
    apiFormat: "openai_chat",
    routes: brandedRoutes(
      "claude-sonnet-5",
      "claude-sonnet-5",
      "claude-haiku-4.5",
    ),
    providerType: "github_copilot",
    requiresOAuth: true,
  }),
  desktopPreset(VENDORS.codex, {
    apiFormat: "openai_responses",
    routes: brandedRoutes("gpt-5.6", "gpt-5.6", "gpt-5.6-luna"),
    providerType: "codex_oauth",
    requiresOAuth: true,
  }),
  desktopPreset(VENDORS.deepseek, {
    routes: brandedRoutes(
      "deepseek-v4-pro",
      "deepseek-v4-pro",
      "deepseek-v4-flash",
    ),
    iconColor: "#1E88E5",
  }),
  desktopPreset(VENDORS.opencodeGo, {
    apiFormat: "openai_chat",
    routes: brandedRoutes("deepseek-v4-flash"),
    endpointCandidates: ["https://opencode.ai/zen/go"],
  }),
  desktopPreset(VENDORS.zhipuGlm, { routes: brandedRoutes("glm-5.1") }),
  desktopPreset(VENDORS.zhipuGlmEn, { routes: brandedRoutes("glm-5.1") }),
  desktopPreset(VENDORS.baiduQianfanCodingPlan, {
    routes: brandedRoutes("qianfan-code-latest"),
    endpointCandidates: ["https://qianfan.baidubce.com/anthropic/coding"],
  }),
  desktopPreset(VENDORS.bailian, {
    baseUrl: "https://dashscope.aliyuncs.com/apps/anthropic",
    mode: "proxy",
  }),
  desktopPreset(VENDORS.bailianForCoding, { mode: "proxy" }),
  desktopPreset(VENDORS.kimi, {
    baseUrl: "https://api.moonshot.cn/anthropic",
    routes: brandedRoutes("kimi-k2.7-code"),
  }),
  desktopPreset(VENDORS.kimiForCoding, { mode: "proxy" }),
  desktopPreset(
    {
      name: "StepFun",
      websiteUrl: "https://platform.stepfun.com/step-plan",
      apiKeyUrl: "https://platform.stepfun.com/interface-key",
      category: "cn_official",
      icon: "stepfun",
      iconColor: "#16D6D2",
    },
    {
      baseUrl: "https://api.stepfun.com/step_plan",
      routes: brandedRoutes("step-3.5-flash-2603"),
      endpointCandidates: ["https://api.stepfun.com/step_plan"],
    },
  ),
  desktopPreset(VENDORS.stepfunEn, {
    routes: brandedRoutes("step-3.5-flash-2603"),
    endpointCandidates: ["https://api.stepfun.ai/step_plan"],
  }),
  desktopPreset(VENDORS.modelscope, {
    routes: brandedRoutes("ZhipuAI/GLM-5.1"),
  }),
  desktopPreset(VENDORS.longcat, {
    baseUrl: "https://api.longcat.chat/anthropic",
    routes: brandedRoutes("LongCat-2.0"),
  }),
  desktopPreset(VENDORS.minimax, {
    baseUrl: "https://api.minimaxi.com/anthropic",
    routes: brandedRoutes("MiniMax-M2.7"),
  }),
  desktopPreset(VENDORS.minimaxEn, {
    baseUrl: "https://api.minimax.io/anthropic",
    routes: brandedRoutes("MiniMax-M2.7"),
  }),
  desktopPreset(VENDORS.bailing, { routes: brandedRoutes("Ling-2.5-1T") }),
  desktopPreset(VENDORS.aihubmix, {
    apiKeyUrl: "https://aihubmix.com",
    apiKeyField: "ANTHROPIC_API_KEY",
    endpointCandidates: ["https://aihubmix.com", "https://api.aihubmix.com"],
    icon: "aihubmix",
    iconColor: "#006FFB",
  }),
  desktopPreset(VENDORS.cherryin, {
    routes: mappedRoutes(
      "anthropic/claude-sonnet-5",
      "anthropic/claude-opus-4.8",
      "anthropic/claude-haiku-4.5",
    ),
    endpointCandidates: ["https://open.cherryin.net"],
  }),
  desktopPreset(VENDORS.siliconflow, {
    routes: brandedRoutes("Pro/MiniMaxAI/MiniMax-M2.7"),
  }),
  desktopPreset(VENDORS.siliconflowEn, {
    routes: brandedRoutes("MiniMaxAI/MiniMax-M2.7"),
  }),
  desktopPreset(VENDORS.dmxapi, {
    apiKeyUrl: "https://www.dmxapi.cn",
    endpointCandidates: ["https://www.dmxapi.cn", "https://api.dmxapi.cn"],
  }),
  desktopPreset(VENDORS.packycode, {
    endpointCandidates: [
      "https://www.packyapi.com",
      "https://api-slb.packyapi.com",
    ],
  }),
  desktopPreset(VENDORS.apikeyFun, {
    endpointCandidates: ["https://api.apikey.fun", "https://slb.apikey.fun"],
  }),
  desktopPreset(VENDORS.apinebula, {
    endpointCandidates: ["https://apinebula.com"],
  }),
  desktopPreset(VENDORS.atlascloud, {
    endpointCandidates: ["https://api.atlascloud.ai"],
  }),
  desktopPreset(VENDORS.sudocode, {
    endpointCandidates: ["https://api.sudocode.chat"],
  }),
  desktopPreset(VENDORS.claudeapi),
  desktopPreset(VENDORS.code0),
  desktopPreset(VENDORS.nekocode),
  desktopPreset(VENDORS.claudecn),
  desktopPreset(VENDORS.runapi),
  desktopPreset(VENDORS.relaxycode),
  desktopPreset(VENDORS.cubence, {
    endpointCandidates: [
      "https://api.cubence.com",
      "https://api-cf.cubence.com",
      "https://api-dmit.cubence.com",
      "https://api-bwg.cubence.com",
    ],
  }),
  desktopPreset(VENDORS.aigocode, {
    endpointCandidates: ["https://api.aigocode.com"],
  }),
  desktopPreset(VENDORS.rightcode),
  desktopPreset(VENDORS.aicodemirror, {
    category: "third_party",
    endpointCandidates: [
      "https://api.aicodemirror.com/api/claudecode",
      "https://api.claudecode.net.cn/api/claudecode",
    ],
  }),
  desktopPreset(VENDORS.crazyrouter, {
    category: "third_party",
    endpointCandidates: ["https://cn.crazyrouter.com"],
  }),
  desktopPreset(VENDORS.sssaicode, {
    endpointCandidates: [
      "https://node-hk.sssaicodeapi.com/api",
      "https://node-hk.sssaiapi.com/api",
      "https://node-cf.sssaicodeapi.com/api",
    ],
  }),
  desktopPreset(VENDORS.compshare, {
    endpointCandidates: ["https://api.modelverse.cn"],
  }),
  desktopPreset(VENDORS.compshareCodingPlan, {
    endpointCandidates: ["https://cp.compshare.cn"],
  }),
  desktopPreset(VENDORS.micu, {
    endpointCandidates: ["https://www.micuapi.ai"],
  }),
  desktopPreset(VENDORS.etokAi),
  desktopPreset(VENDORS.eFlowcode, {
    endpointCandidates: ["https://e-flowcode.cc"],
  }),
  desktopPreset(VENDORS.openrouter, {
    mode: "proxy",
    routes: mappedRoutes(
      "anthropic/claude-sonnet-5",
      "anthropic/claude-opus-4.8",
      "anthropic/claude-haiku-4.5",
      true,
    ),
    iconColor: "#6566F1",
  }),
  desktopPreset(VENDORS.therouter, {
    mode: "proxy",
    routes: mappedRoutes(
      "anthropic/claude-sonnet-5",
      "anthropic/claude-opus-4.8",
      "anthropic/claude-haiku-4.5",
      true,
    ),
    endpointCandidates: ["https://api.therouter.ai"],
  }),
  desktopPreset(VENDORS.novitaAi, {
    routes: brandedRoutes("zai-org/glm-5.1"),
    endpointCandidates: ["https://api.novita.ai/anthropic"],
  }),
  desktopPreset(VENDORS.nvidia, {
    apiFormat: "openai_chat",
    routes: brandedRoutes("moonshotai/kimi-k2.5"),
  }),
  desktopPreset(VENDORS.pipellm),
  desktopPreset(VENDORS.xiaomiMimo, {
    baseUrl: "https://api.xiaomimimo.com/anthropic",
    routes: brandedRoutes("mimo-v2.5-pro"),
  }),
  desktopPreset(VENDORS.xiaomiMimoTokenPlanChina, {
    baseUrl: "https://token-plan-cn.xiaomimimo.com/anthropic",
    routes: brandedRoutes("mimo-v2.5-pro"),
  }),
];
