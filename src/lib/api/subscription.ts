import { commands as balanceCommands } from "./bindings/balance";
import { commands as codexoauthCommands } from "./bindings/codex_oauth";
import { commands as codingplanCommands } from "./bindings/coding_plan";
import { commands as subscriptionCommands } from "./bindings/subscription";
import { unwrap } from "@/lib/api/invoke";
import type { SubscriptionQuota } from "@/types/subscription";

export const subscriptionApi = {
  getQuota: (tool: string): Promise<SubscriptionQuota> =>
    unwrap(subscriptionCommands.getSubscriptionQuota(tool)),
  getCodexOauthQuota: (accountId: string | null): Promise<SubscriptionQuota> =>
    unwrap(codexoauthCommands.getCodexOauthQuota(accountId ?? null)),
  getCodingPlanQuota: (
    baseUrl: string,
    apiKey: string,
    // 火山方舟用账号 AK/SK 签名查询用量；其他供应商不传。
    accessKeyId?: string | null,
    secretAccessKey?: string | null,
    // 智谱团队版（zhipu_team）靠显式标识路由（base_url 与个人版相同无法区分）。
    codingPlanProvider?: string | null,
    teamOrganizationId?: string | null,
    teamProjectId?: string | null,
  ): Promise<SubscriptionQuota> =>
    unwrap(
      codingplanCommands.getCodingPlanQuota(
        baseUrl,
        apiKey,
        accessKeyId ?? null,
        secretAccessKey ?? null,
        codingPlanProvider ?? null,
        teamOrganizationId ?? null,
        teamProjectId ?? null,
      ),
    ),
  getBalance: (
    baseUrl: string,
    apiKey: string,
  ): Promise<import("@/types").UsageResult> =>
    unwrap(balanceCommands.getBalance(baseUrl, apiKey)),
};
