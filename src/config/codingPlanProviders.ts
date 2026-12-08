/**
 * Coding Plan 供应商的 base_url 路由表。
 *
 * 与后端 `src-tauri/src/services/coding_plan.rs::detect_provider` 保持一致：
 * 按解析后的主机名（必要时加路径前缀）匹配，而不是对整串 URL 做子串匹配——
 * 中转站 URL 若在 path/query 中嵌入官方域名（如 `https://gw.example.com/bigmodel.cn/anthropic`），
 * 不应被识别为官方供应商，否则会把中转站 key 发往官方主机。
 * 新增供应商时改这一处即可（UsageScriptModal 下拉 + useProviderActions
 * 新建自动注入 + 托盘识别全部复用）。
 */
import { createUsageScript } from "@/types";
import { TEMPLATE_TYPES } from "@/config/constants";

export interface ParsedBaseUrl {
  /** 小写主机名（不含端口） */
  host: string;
  /** 小写路径（以 `/` 开头） */
  path: string;
}

/**
 * 解析 base_url 为小写的 host / path；无 `://` 时补 `https://`
 * （兼容 `open.bigmodel.cn/api/anthropic` 这类无 scheme 写法）。
 * 无法解析或没有主机名时返回 null，永不抛错。与后端
 * `coding_plan::parse_base_url_host_path` 同效。
 */
export function parseBaseUrl(
  baseUrl: string | undefined | null,
): ParsedBaseUrl | null {
  if (typeof baseUrl !== "string") return null;
  const trimmed = baseUrl.trim();
  if (!trimmed) return null;
  const candidate = trimmed.includes("://") ? trimmed : `https://${trimmed}`;
  try {
    const url = new URL(candidate);
    const host = url.hostname.toLowerCase();
    if (!host) return null;
    return { host, path: url.pathname.toLowerCase() };
  } catch {
    return null;
  }
}

/** host 等于 domain 或是其子域（要求点号边界：`evilbigmodel.cn` 不匹配 `bigmodel.cn`） */
export function hostMatches(host: string, domain: string): boolean {
  return host === domain || host.endsWith(`.${domain}`);
}

/** 把基于 host/path 的判定包装成 `matchesBaseUrl`（解析失败即不匹配） */
export function matchByHost(
  predicate: (parsed: ParsedBaseUrl) => boolean,
): (baseUrl: string) => boolean {
  return (baseUrl) => {
    const parsed = parseBaseUrl(baseUrl);
    return parsed !== null && predicate(parsed);
  };
}

export interface CodingPlanProviderEntry {
  /** 与后端 QuotaTier 的 `codingPlanProvider` 取值对齐 */
  id: "kimi" | "zhipu" | "zhipu_team" | "minimax" | "zenmux" | "volcengine";
  /** UsageScriptModal 下拉显示用 */
  label: string;
  /** base_url 匹配规则（不抛错；无法解析的 URL 返回 false） */
  matchesBaseUrl: (baseUrl: string) => boolean;
}

export const CODING_PLAN_PROVIDERS: readonly CodingPlanProviderEntry[] = [
  {
    id: "kimi",
    label: "Kimi For Coding",
    matchesBaseUrl: matchByHost(
      ({ host, path }) => host === "api.kimi.com" && path.startsWith("/coding"),
    ),
  },
  {
    id: "zhipu",
    label: "Zhipu GLM (智谱)",
    matchesBaseUrl: matchByHost(
      ({ host }) =>
        hostMatches(host, "bigmodel.cn") || hostMatches(host, "api.z.ai"),
    ),
  },
  {
    // 智谱团队套餐（Team Plan）。base_url 与个人版智谱（open.bigmodel.cn）相同，
    // 无法靠 base_url 自动区分——靠显式 codingPlanProvider === "zhipu_team" 路由。
    // 个人版 zhipu 排在前面，detectCodingPlanProvider 首匹配仍命中个人版，
    // 故团队版永不被 injectCodingPlanUsageScript 自动注入（必须用户手动选）。
    // 规则仅占位（下拉展示用），实际不参与自动检测。
    id: "zhipu_team",
    label: "Zhipu GLM Team (智谱团队)",
    matchesBaseUrl: matchByHost(({ host }) => hostMatches(host, "bigmodel.cn")),
  },
  {
    id: "minimax",
    label: "MiniMax",
    matchesBaseUrl: matchByHost(
      ({ host }) => host === "api.minimaxi.com" || host === "api.minimax.io",
    ),
  },
  {
    // ZenMux 刻意保持整串子串匹配（不按 host 解析）：后端查询的是用户自己配置的
    // base_url，不会把 key 发往其他主机。注意此处 `/zenmux\./i` 有意比后端
    // coding_plan.rs::detect_provider 的 `base_url.to_lowercase().contains("zenmux")`
    // 更窄：路径式 / loopback URL（如 `http://127.0.0.1:8080/zenmux`）后端能识别，
    // 前端却不会自动检测——两端规则均按 DATA-14 决定保持原样，并非遗漏。
    id: "zenmux",
    label: "ZenMux",
    matchesBaseUrl: (baseUrl) => /zenmux\./i.test(baseUrl),
  },
  {
    // 火山方舟 Agent Plan / Coding Plan。base_url 形如
    // ark.cn-beijing.volces.com/api/coding[/v3]；与后端 detect_provider 的
    // `volces.com` 主机 + `/api/coding` 路径前缀判断同效。
    id: "volcengine",
    label: "火山方舟 (Volcengine)",
    matchesBaseUrl: matchByHost(
      ({ host, path }) =>
        hostMatches(host, "volces.com") && path.startsWith("/api/coding"),
    ),
  },
] as const;

/** 根据 Base URL 自动检测 Coding Plan 供应商；未命中返回 null */
export function detectCodingPlanProvider(
  baseUrl: string | undefined | null,
): CodingPlanProviderEntry["id"] | null {
  if (!baseUrl) return null;
  for (const cp of CODING_PLAN_PROVIDERS) {
    if (cp.matchesBaseUrl(baseUrl)) return cp.id;
  }
  return null;
}

/**
 * 新建 Claude 供应商时，若 `ANTHROPIC_BASE_URL` 命中 Coding Plan 路由表，
 * 自动把 `meta.usage_script` 标记为 token_plan 并启用。
 *
 * - 仅在 `meta.usage_script` 完全缺失时注入，不覆盖用户/UsageScriptModal 已有配置
 * - 仅对 Claude app 生效：后端 `commands/provider.rs` 的 token_plan 分支只处理 Claude
 *   supplier 的 `settings_config.env.ANTHROPIC_BASE_URL`
 * - code 置空：Rust 端走专用 `coding_plan::get_coding_plan_quota`，不执行 JS 脚本
 */
export function injectCodingPlanUsageScript<
  T extends {
    settingsConfig?: Record<string, any>;
    meta?: Record<string, any>;
  },
>(appId: string, provider: T): T {
  if (appId !== "claude") return provider;
  if (provider.meta?.usage_script) return provider;

  const baseUrl = provider.settingsConfig?.env?.ANTHROPIC_BASE_URL;
  const codingPlanProvider = detectCodingPlanProvider(
    typeof baseUrl === "string" ? baseUrl : null,
  );
  if (!codingPlanProvider) return provider;

  return {
    ...provider,
    meta: {
      ...(provider.meta ?? {}),
      usage_script: createUsageScript({
        enabled: true,
        templateType: TEMPLATE_TYPES.TOKEN_PLAN,
        codingPlanProvider,
      }),
    },
  };
}
