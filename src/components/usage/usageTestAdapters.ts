import type { TFunction } from "i18next";
import type { QueryKey } from "@tanstack/react-query";
import type { AppId } from "@/lib/api";
import { usageApi } from "@/lib/api";
import { copilotGetUsage, copilotGetUsageForAccount } from "@/lib/api/copilot";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { usageKeys } from "@/lib/query/usage";
import { PROVIDER_TYPES, TEMPLATE_TYPES } from "@/config/constants";
import type { Provider, UsageData, UsageResult, UsageScript } from "@/types";
import type { SubscriptionQuota } from "@/types/subscription";
import { formatUsageDataSummary } from "@/utils/usageDisplay";

// REF-23：UsageScriptModal「测试」按钮按模板拆成独立适配器。
// 适配器只负责调用接口并把结果归一化；toast 与缓存写入由组件统一处理。

export interface UsageTestContext {
  provider: Provider;
  appId: AppId;
  script: UsageScript;
  /** 供应商自身的凭据（extractCredentials 的结果） */
  credentials: { apiKey?: string; baseUrl?: string };
  t: TFunction;
}

export type UsageTestOutcome =
  | {
      ok: true;
      /** 追加在 "测试成功" 之后的摘要 */
      summary: string;
      /** 成功后写入的 React Query 缓存 */
      cache: { key: QueryKey; data: unknown };
    }
  | { ok: false; error?: string };

type UsageTestAdapter = (ctx: UsageTestContext) => Promise<UsageTestOutcome>;

const summarizeUsage = (data: UsageData[], t: TFunction) =>
  data
    .map((plan) =>
      formatUsageDataSummary(plan, {
        invalid: t("usage.invalid"),
        remaining: t("usage.remaining"),
        used: t("usage.used"),
      }),
    )
    .join(", ");

const summarizeTiers = (quota: SubscriptionQuota) =>
  quota.tiers
    .map((tier) => `${tier.name}: ${Math.round(tier.utilization)}%`)
    .join(", ");

const usageOutcome = (
  ctx: UsageTestContext,
  result: UsageResult,
): UsageTestOutcome =>
  result.success && result.data && result.data.length > 0
    ? {
        ok: true,
        summary: summarizeUsage(result.data, ctx.t),
        cache: {
          key: usageKeys.script(ctx.provider.id, ctx.appId),
          data: result,
        },
      }
    : { ok: false, error: result.error ?? undefined };

/** 官方订阅额度：CLI/OAuth 凭据 + 官方 API */
const officialSubscription: UsageTestAdapter = async (ctx) => {
  const { subscriptionApi } = await import("@/lib/api/subscription");
  const quota = await subscriptionApi.getQuota(ctx.appId);
  return quota.success && quota.tiers.length > 0
    ? {
        ok: true,
        summary: summarizeTiers(quota),
        cache: { key: ["subscription", "quota", ctx.appId], data: quota },
      }
    : { ok: false, error: quota.error ?? undefined };
};

/** 官方余额查询 */
const balance: UsageTestAdapter = async (ctx) => {
  const { subscriptionApi } = await import("@/lib/api/subscription");
  const result = await subscriptionApi.getBalance(
    ctx.credentials.baseUrl ?? "",
    ctx.credentials.apiKey ?? "",
  );
  return usageOutcome(ctx, result);
};

/**
 * Coding Plan：ZenMux 手填 baseUrl/apiKey；火山是 native 供应商，baseUrl 走推理
 * 配置，另用账号 AK/SK 签名查询控制面用量；智谱团队版带组织/项目。
 */
const tokenPlan: UsageTestAdapter = async (ctx) => {
  const { script, credentials } = ctx;
  const isZenMux = script.codingPlanProvider === "zenmux";
  const isVolcengine = script.codingPlanProvider === "volcengine";
  const isZhipuTeam = script.codingPlanProvider === "zhipu_team";
  const { subscriptionApi } = await import("@/lib/api/subscription");
  const quota = await subscriptionApi.getCodingPlanQuota(
    isZenMux ? (script.baseUrl ?? "") : (credentials.baseUrl ?? ""),
    isZenMux ? (script.apiKey ?? "") : (credentials.apiKey ?? ""),
    isVolcengine ? script.accessKeyId : undefined,
    isVolcengine ? script.secretAccessKey : undefined,
    isZhipuTeam ? script.codingPlanProvider : undefined,
    isZhipuTeam ? script.teamOrganizationId : undefined,
    isZhipuTeam ? script.teamProjectId : undefined,
  );
  if (!(quota.success && quota.tiers.length > 0)) {
    return { ok: false, error: quota.error ?? undefined };
  }
  // 将结果转换为 UsageResult 格式更新缓存
  return {
    ok: true,
    summary: summarizeTiers(quota),
    cache: {
      key: usageKeys.script(ctx.provider.id, ctx.appId),
      data: {
        success: true,
        data: quota.tiers.map((tier) => ({
          planName: tier.name,
          remaining: 100 - tier.utilization,
          total: 100,
          used: tier.utilization,
          unit: "%",
        })),
      },
    },
  };
};

/** GitHub Copilot：premium interactions 配额 */
const githubCopilot: UsageTestAdapter = async (ctx) => {
  const { t } = ctx;
  const accountId = resolveManagedAccountId(
    ctx.provider.meta,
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
      key: usageKeys.script(ctx.provider.id, ctx.appId),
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

/** 通用 / NewAPI / 自定义脚本：后端沙箱执行 */
const scriptTemplate =
  (template: string | null): UsageTestAdapter =>
  async (ctx) => {
    const { script } = ctx;
    const result = await usageApi.testScript(
      ctx.provider.id,
      ctx.appId,
      script.code,
      script.timeout,
      script.apiKey,
      script.baseUrl,
      script.accessToken,
      script.userId,
      (template ?? undefined) as "custom" | "general" | "newapi" | undefined,
    );
    return usageOutcome(ctx, result);
  };

/** 按模板选择测试适配器 */
export function usageTestAdapterFor(template: string | null): UsageTestAdapter {
  switch (template) {
    case TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION:
      return officialSubscription;
    case TEMPLATE_TYPES.BALANCE:
      return balance;
    case TEMPLATE_TYPES.TOKEN_PLAN:
      return tokenPlan;
    case TEMPLATE_TYPES.GITHUB_COPILOT:
      return githubCopilot;
    default:
      return scriptTemplate(template);
  }
}
