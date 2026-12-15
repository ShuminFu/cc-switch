import { urlHostIs } from "@/utils/urlHost";

/**
 * 官方余额查询供应商。CCS-041: matched by parsed host (equal to or a
 * subdomain of a vendor host), mirroring `balance.rs::detect_provider`, so a
 * relay URL that merely mentions a vendor is not treated as that vendor.
 */
export const BALANCE_PROVIDERS = [
  { id: "deepseek", label: "DeepSeek", hosts: ["api.deepseek.com"] },
  {
    id: "stepfun",
    label: "StepFun",
    hosts: ["api.stepfun.ai", "api.stepfun.com"],
  },
  {
    id: "siliconflow",
    label: "SiliconFlow",
    hosts: ["api.siliconflow.cn", "api.siliconflow.com"],
  },
  { id: "openrouter", label: "OpenRouter", hosts: ["openrouter.ai"] },
  { id: "novita", label: "Novita AI", hosts: ["api.novita.ai"] },
] as const;

export type BalanceProviderEntry = (typeof BALANCE_PROVIDERS)[number];

export function balanceProviderMatches(
  bp: BalanceProviderEntry,
  baseUrl: string,
): boolean {
  return bp.hosts.some((host) => urlHostIs(baseUrl, host));
}

/** 根据 Base URL 自动检测余额查询供应商 */
export function detectBalanceProvider(baseUrl: string | undefined): boolean {
  if (!baseUrl) return false;
  return BALANCE_PROVIDERS.some((bp) => balanceProviderMatches(bp, baseUrl));
}
