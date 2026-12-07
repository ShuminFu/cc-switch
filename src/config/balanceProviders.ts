/**
 * 官方余额查询供应商的 base_url 路由表。
 *
 * 与后端 `src-tauri/src/services/balance.rs::detect_provider` 保持一致：只按解析后的
 * 主机名匹配，path/query 中嵌入官方域名的中转站 URL 不会命中。
 */
import { hostMatches, matchByHost } from "@/config/codingPlanProviders";

export interface BalanceProviderEntry {
  id: "deepseek" | "stepfun" | "siliconflow" | "openrouter" | "novita";
  /** UsageScriptModal 展示用 */
  label: string;
  /** base_url 匹配规则（不抛错；无法解析的 URL 返回 false） */
  matchesBaseUrl: (baseUrl: string) => boolean;
}

export const BALANCE_PROVIDERS: readonly BalanceProviderEntry[] = [
  {
    id: "deepseek",
    label: "DeepSeek",
    matchesBaseUrl: matchByHost(({ host }) => host === "api.deepseek.com"),
  },
  {
    id: "stepfun",
    label: "StepFun",
    matchesBaseUrl: matchByHost(
      ({ host }) => host === "api.stepfun.ai" || host === "api.stepfun.com",
    ),
  },
  {
    id: "siliconflow",
    label: "SiliconFlow",
    matchesBaseUrl: matchByHost(
      ({ host }) =>
        host === "api.siliconflow.cn" || host === "api.siliconflow.com",
    ),
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    matchesBaseUrl: matchByHost(({ host }) =>
      hostMatches(host, "openrouter.ai"),
    ),
  },
  {
    id: "novita",
    label: "Novita AI",
    matchesBaseUrl: matchByHost(({ host }) => host === "api.novita.ai"),
  },
] as const;

/** 根据 Base URL 自动检测余额查询供应商；未命中返回 null */
export function detectBalanceProvider(
  baseUrl: string | undefined | null,
): BalanceProviderEntry["id"] | null {
  if (!baseUrl) return null;
  for (const bp of BALANCE_PROVIDERS) {
    if (bp.matchesBaseUrl(baseUrl)) return bp.id;
  }
  return null;
}
