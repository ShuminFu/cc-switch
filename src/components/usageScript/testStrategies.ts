import type { TFunction } from "i18next";
import type { AppId } from "@/lib/api";
import { usageApi } from "@/lib/api";
import { copilotGetUsage, copilotGetUsageForAccount } from "@/lib/api/copilot";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { queryKeys } from "@/lib/query/keys";
import { usageKeys } from "@/lib/query/usage";
import { PROVIDER_TYPES, TEMPLATE_TYPES } from "@/config/constants";
import type { Provider, UsageData, UsageScript } from "@/types";
import { formatUsageDataSummary } from "@/utils/usageDisplay";
import type { ProviderCredentials } from "./extractProviderCredentials";

export interface UsageTestContext {
  t: TFunction;
  provider: Provider;
  appId: AppId;
  script: UsageScript;
  selectedTemplate: string | null;
  providerCredentials: ProviderCredentials;
}

/** Result of a test run: a summary (plus an optional cache update) or an error detail. */
export type UsageTestOutcome =
  | {
      ok: true;
      summary: string;
      cache?: { key: readonly unknown[]; data: unknown };
    }
  | { ok: false; error: string };

type UsageTestStrategy = (ctx: UsageTestContext) => Promise<UsageTestOutcome>;

const tierSummary = (tiers: { name: string; utilization: number }[]) =>
  tiers
    .map((tier) => `${tier.name}: ${Math.round(tier.utilization)}%`)
    .join(", ");

const planSummary = (t: TFunction, plans: UsageData[]) =>
  plans
    .map((plan) =>
      formatUsageDataSummary(plan, {
        invalid: t("usage.invalid"),
        remaining: t("usage.remaining"),
        used: t("usage.used"),
      }),
    )
    .join(", ");

const noResult = (t: TFunction, error?: string | null): UsageTestOutcome => ({
  ok: false,
  error: error || t("endpointTest.noResult"),
});

/** 官方订阅额度模板使用 CLI/OAuth 凭据和官方 API */
const officialSubscription: UsageTestStrategy = async ({ t, appId }) => {
  const { subscriptionApi } = await import("@/lib/api/subscription");
  const quota = await subscriptionApi.getQuota(appId);
  if (!quota.success || quota.tiers.length === 0)
    return noResult(t, quota.error);
  return {
    ok: true,
    summary: tierSummary(quota.tiers),
    cache: { key: queryKeys.subscription.quota(appId), data: quota },
  };
};

/** 官方余额查询模板使用专用 API */
const balance: UsageTestStrategy = async ({
  t,
  provider,
  appId,
  providerCredentials,
}) => {
  const { subscriptionApi } = await import("@/lib/api/subscription");
  const result = await subscriptionApi.getBalance(
    providerCredentials.baseUrl ?? "",
    providerCredentials.apiKey ?? "",
  );
  if (!result.success || !result.data || result.data.length === 0) {
    return noResult(t, result.error);
  }
  return {
    ok: true,
    summary: planSummary(t, result.data),
    cache: { key: usageKeys.script(provider.id, appId), data: result },
  };
};

/**
 * Coding Plan 模板使用 Rust 原生查询。ZenMux 手填 baseUrl/apiKey；火山是 native
 * 供应商，baseUrl 走推理配置，另用账号 AK/SK 签名查询控制面用量。
 */
const tokenPlan: UsageTestStrategy = async ({
  t,
  provider,
  appId,
  script,
  providerCredentials,
}) => {
  const isZenMux = script.codingPlanProvider === "zenmux";
  const isVolcengine = script.codingPlanProvider === "volcengine";
  const isZhipuTeam = script.codingPlanProvider === "zhipu_team";
  const { subscriptionApi } = await import("@/lib/api/subscription");
  const quota = await subscriptionApi.getCodingPlanQuota(
    isZenMux ? (script.baseUrl ?? "") : (providerCredentials.baseUrl ?? ""),
    isZenMux ? (script.apiKey ?? "") : (providerCredentials.apiKey ?? ""),
    isVolcengine ? script.accessKeyId : undefined,
    isVolcengine ? script.secretAccessKey : undefined,
    isZhipuTeam ? script.codingPlanProvider : undefined,
    isZhipuTeam ? script.teamOrganizationId : undefined,
    isZhipuTeam ? script.teamProjectId : undefined,
  );
  if (!quota.success || quota.tiers.length === 0)
    return noResult(t, quota.error);
  // 将结果转换为 UsageResult 格式更新缓存
  const data = quota.tiers.map((tier) => ({
    planName: tier.name,
    remaining: 100 - tier.utilization,
    total: 100,
    used: tier.utilization,
    unit: "%",
  }));
  return {
    ok: true,
    summary: tierSummary(quota.tiers),
    cache: {
      key: usageKeys.script(provider.id, appId),
      data: { success: true, data },
    },
  };
};

/** Copilot 模板使用专用 API */
const githubCopilot: UsageTestStrategy = async ({ t, provider, appId }) => {
  const accountId = resolveManagedAccountId(
    provider.meta,
    PROVIDER_TYPES.GITHUB_COPILOT,
  );
  const usage = accountId
    ? await copilotGetUsageForAccount(accountId)
    : await copilotGetUsage();
  const premium = usage.quota_snapshots.premium_interactions;
  return {
    ok: true,
    summary: `[${usage.copilot_plan}] ${t("usage.remaining")} ${premium.remaining}/${premium.entitlement} (${t("usageScript.resetDate")}: ${usage.quota_reset_date})`,
    cache: {
      key: usageKeys.script(provider.id, appId),
      data: {
        success: true,
        data: [
          {
            planName: usage.copilot_plan,
            remaining: premium.remaining,
            total: premium.entitlement,
            used: premium.entitlement - premium.remaining,
            unit: t("usageScript.premiumRequests"),
          },
        ],
      },
    },
  };
};

/** Custom / General / New API: run the user's script in the backend sandbox. */
const userScript: UsageTestStrategy = async ({
  t,
  provider,
  appId,
  script,
  selectedTemplate,
}) => {
  const result = await usageApi.testScript(
    provider.id,
    appId,
    script.code,
    script.timeout,
    script.apiKey,
    script.baseUrl,
    script.accessToken,
    script.userId,
    selectedTemplate as "custom" | "general" | "newapi" | undefined,
    script.allowPrivateNetwork,
  );
  if (!result.success || !result.data || result.data.length === 0) {
    return noResult(t, result.error);
  }
  return {
    ok: true,
    summary: planSummary(t, result.data),
    // 测试成功后，更新主界面列表的用量查询缓存
    cache: { key: usageKeys.script(provider.id, appId), data: result },
  };
};

/** REF-16: one test strategy per template (was five copied if-branches). */
export const USAGE_TEST_STRATEGIES: Record<string, UsageTestStrategy> = {
  [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION]: officialSubscription,
  [TEMPLATE_TYPES.BALANCE]: balance,
  [TEMPLATE_TYPES.TOKEN_PLAN]: tokenPlan,
  [TEMPLATE_TYPES.GITHUB_COPILOT]: githubCopilot,
};

export function runUsageTest(ctx: UsageTestContext): Promise<UsageTestOutcome> {
  const strategy =
    USAGE_TEST_STRATEGIES[ctx.selectedTemplate ?? ""] ?? userScript;
  return strategy(ctx);
}
