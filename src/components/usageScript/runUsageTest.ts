import type { QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import type { Provider, UsageData, UsageResult, UsageScript } from "@/types";
import { usageApi, type AppId } from "@/lib/api";
import { copilotGetUsage, copilotGetUsageForAccount } from "@/lib/api/copilot";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { extractErrorMessage } from "@/utils/errorUtils";
import { formatUsageDataSummary } from "@/utils/usageDisplay";
import { subscriptionKeys, usageScriptKeys } from "@/lib/query/keys";
import {
  PROVIDER_TYPES,
  TEMPLATE_TYPES,
  type TemplateType,
} from "@/config/constants";
import type { UsageCredentials } from "./templates";

type Translate = (key: string, options?: Record<string, unknown>) => string;

interface RunUsageTestInput {
  template: TemplateType;
  script: UsageScript;
  credentials: UsageCredentials;
  provider: Provider;
  appId: AppId;
  queryClient: QueryClient;
  t: Translate;
}

interface QuotaTier {
  name: string;
  utilization: number;
}

const toastSuccess = (t: Translate, summary: string) =>
  toast.success(`${t("usageScript.testSuccess")}${summary}`, {
    duration: 3000,
    closeButton: true,
  });

const toastFailure = (t: Translate, error?: string | null) =>
  toast.error(
    `${t("usageScript.testFailed")}: ${error || t("endpointTest.noResult")}`,
    { duration: 5000 },
  );

const tiersSummary = (tiers: QuotaTier[]) =>
  tiers
    .map((tier) => `${tier.name}: ${Math.round(tier.utilization)}%`)
    .join(", ");

const usageSummary = (data: UsageData[], t: Translate) =>
  data
    .map((d) =>
      formatUsageDataSummary(d, {
        invalid: t("usage.invalid"),
        remaining: t("usage.remaining"),
        used: t("usage.used"),
      }),
    )
    .join(", ");

/** Runs the selected template's usage query once and reports via toasts. */
export async function runUsageTest({
  template,
  script,
  credentials,
  provider,
  appId,
  queryClient,
  t,
}: RunUsageTestInput): Promise<void> {
  const scriptKey = usageScriptKeys.byProvider(provider.id, appId);
  try {
    if (template === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION) {
      const { subscriptionApi } = await import("@/lib/api/subscription");
      const quota = await subscriptionApi.getQuota(appId);
      if (quota.success && quota.tiers.length > 0) {
        toastSuccess(t, tiersSummary(quota.tiers));
        queryClient.setQueryData(subscriptionKeys.quota(appId), quota);
      } else {
        toastFailure(t, quota.error);
      }
      return;
    }

    if (template === TEMPLATE_TYPES.BALANCE) {
      const { subscriptionApi } = await import("@/lib/api/subscription");
      const result = await subscriptionApi.getBalance(
        credentials.baseUrl ?? "",
        credentials.apiKey ?? "",
      );
      if (result.success && result.data && result.data.length > 0) {
        toastSuccess(t, usageSummary(result.data, t));
        queryClient.setQueryData(scriptKey, result);
      } else {
        toastFailure(t, result.error);
      }
      return;
    }

    if (template === TEMPLATE_TYPES.TOKEN_PLAN) {
      // ZenMux uses the hand-entered endpoint/key; the others query with the
      // provider's credentials (Volcengine additionally signs with AK/SK).
      const planProvider = script.codingPlanProvider;
      const isZenMux = planProvider === "zenmux";
      const isVolcengine = planProvider === "volcengine";
      const isZhipuTeam = planProvider === "zhipu_team";
      const { subscriptionApi } = await import("@/lib/api/subscription");
      const quota = await subscriptionApi.getCodingPlanQuota(
        isZenMux ? (script.baseUrl ?? "") : (credentials.baseUrl ?? ""),
        isZenMux ? (script.apiKey ?? "") : (credentials.apiKey ?? ""),
        isVolcengine ? script.accessKeyId : undefined,
        isVolcengine ? script.secretAccessKey : undefined,
        // Same routing as the saved query: an explicit id wins; the backend
        // only falls back to detecting it from base_url when it is missing.
        planProvider,
        isZhipuTeam ? script.teamOrganizationId : undefined,
        isZhipuTeam ? script.teamProjectId : undefined,
      );
      if (quota.success && quota.tiers.length > 0) {
        toastSuccess(t, tiersSummary(quota.tiers));
        const result: UsageResult = {
          success: true,
          data: quota.tiers.map((tier) => ({
            planName: tier.name,
            remaining: 100 - tier.utilization,
            total: 100,
            used: tier.utilization,
            unit: "%",
          })),
        };
        queryClient.setQueryData(scriptKey, result);
      } else {
        toastFailure(t, quota.error);
      }
      return;
    }

    if (template === TEMPLATE_TYPES.GITHUB_COPILOT) {
      const accountId = resolveManagedAccountId(
        provider.meta,
        PROVIDER_TYPES.GITHUB_COPILOT,
      );
      const usage = accountId
        ? await copilotGetUsageForAccount(accountId)
        : await copilotGetUsage();
      const premium = usage.quota_snapshots.premium_interactions;
      toastSuccess(
        t,
        `[${usage.copilot_plan}] ${t("usage.remaining")} ${premium.remaining}/${premium.entitlement} (${t("usageScript.resetDate")}: ${usage.quota_reset_date})`,
      );
      const result: UsageResult = {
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
      };
      queryClient.setQueryData(scriptKey, result);
      return;
    }

    const result = await usageApi.testScript(
      provider.id,
      appId,
      script.code,
      script.timeout,
      script.apiKey,
      script.baseUrl,
      script.accessToken,
      script.userId,
      template,
    );
    if (result.success && result.data && result.data.length > 0) {
      toastSuccess(t, usageSummary(result.data, t));
      // Refresh the provider list's usage cache with the test result.
      queryClient.setQueryData(scriptKey, result);
    } else {
      toastFailure(t, result.error);
    }
  } catch (error: unknown) {
    // Backend Err(String) rejects with a bare string, so read it generically.
    toastFailure(t, extractErrorMessage(error) || t("common.unknown"));
  }
}
