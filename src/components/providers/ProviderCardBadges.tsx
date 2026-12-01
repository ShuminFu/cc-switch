import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import type { ProviderHealth } from "@/types/proxy";
import { getAppTraits } from "@/config/appTraits";
import { ProviderHealthBadge } from "@/components/providers/ProviderHealthBadge";
import { FailoverPriorityBadge } from "@/components/providers/FailoverPriorityBadge";
import { SpendLimitBadge } from "@/components/providers/SpendLimitBadge";
import { ProviderDataStateBadge } from "@/components/providers/ProviderDataStateBadge";

interface ProviderCardBadgesProps {
  provider: Provider;
  appId: AppId;
  isOmo: boolean;
  isOmoSlim: boolean;
  codexNeedsRouting: boolean;
  supportsOfficialRouting: boolean;
  isProxyTakeover: boolean;
  isProxyRunning: boolean;
  isInFailoverQueue: boolean;
  isAutoFailoverEnabled: boolean;
  failoverPriority?: number;
  health?: ProviderHealth;
  isHermesReadOnly: boolean;
}

/** REF-26: the badge row next to a provider card's name. */
export function ProviderCardBadges({
  provider,
  appId,
  isOmo,
  isOmoSlim,
  codexNeedsRouting,
  supportsOfficialRouting,
  isProxyTakeover,
  isProxyRunning,
  isInFailoverQueue,
  isAutoFailoverEnabled,
  failoverPriority,
  health,
  isHermesReadOnly,
}: ProviderCardBadgesProps) {
  const { t } = useTranslation();
  const traits = getAppTraits(appId);
  return (
    <>
      {isOmo && (
        <span className="inline-flex items-center rounded-md bg-violet-100 px-1.5 py-0.5 text-[11px] font-semibold text-violet-700 dark:bg-violet-900/40 dark:text-violet-300">
          OMO
        </span>
      )}

      {isOmoSlim && (
        <span className="inline-flex items-center rounded-md bg-indigo-100 px-1.5 py-0.5 text-[11px] font-semibold text-indigo-700 dark:bg-indigo-900/40 dark:text-indigo-300">
          Slim
        </span>
      )}

      {traits.claudeDesktopBridge &&
        provider.category !== "official" &&
        provider.meta?.claudeDesktopMode === "proxy" && (
          <span className="inline-flex items-center rounded-md bg-sky-100 px-1.5 py-0.5 text-[11px] font-semibold text-sky-700 dark:bg-sky-900/40 dark:text-sky-300">
            {t("claudeDesktop.modeProxy")}
          </span>
        )}

      {traits.routingBadges === "claudeCode" &&
        provider.category !== "official" &&
        provider.meta?.apiFormat &&
        provider.meta.apiFormat !== "anthropic" && (
          <span className="inline-flex items-center rounded-md bg-sky-100 px-1.5 py-0.5 text-[11px] font-semibold text-sky-700 dark:bg-sky-900/40 dark:text-sky-300">
            {t("claudeCode.needsRouting")}
          </span>
        )}

      {codexNeedsRouting && (
        <span className="inline-flex items-center rounded-md bg-sky-100 px-1.5 py-0.5 text-[11px] font-semibold text-sky-700 dark:bg-sky-900/40 dark:text-sky-300">
          {t("codex.needsRouting")}
        </span>
      )}

      {traits.routingBadges === "claudeCode" &&
        provider.category === "official" && (
          <span className="inline-flex items-center rounded-md bg-slate-200 px-1.5 py-0.5 text-[11px] font-semibold text-slate-700 dark:bg-slate-700/60 dark:text-slate-200">
            {t("claudeCode.noRoutingSupport")}
          </span>
        )}

      {traits.routingBadges === "codex" && supportsOfficialRouting && (
        <span className="inline-flex items-center rounded-md bg-sky-100 px-1.5 py-0.5 text-[11px] font-semibold text-sky-700 dark:bg-sky-900/40 dark:text-sky-300">
          {isProxyTakeover
            ? t("codex.officialRouting")
            : t("codex.nativeLogin")}
        </span>
      )}

      {traits.routingBadges === "codex" &&
        provider.category === "official" &&
        !supportsOfficialRouting && (
          <span className="inline-flex items-center rounded-md bg-slate-200 px-1.5 py-0.5 text-[11px] font-semibold text-slate-700 dark:bg-slate-700/60 dark:text-slate-200">
            {t("codex.noRoutingSupport")}
          </span>
        )}

      {isProxyRunning && isInFailoverQueue && health && (
        <ProviderHealthBadge
          consecutiveFailures={health.consecutive_failures}
          isHealthy={health.is_healthy}
        />
      )}

      {isAutoFailoverEnabled && isInFailoverQueue && failoverPriority && (
        <FailoverPriorityBadge priority={failoverPriority} />
      )}

      {(provider.meta?.limitDailyUsd || provider.meta?.limitMonthlyUsd) && (
        <SpendLimitBadge providerId={provider.id} appType={appId} />
      )}

      {provider.category === "third_party" && provider.meta?.isPartner && (
        <span
          className="text-yellow-500 dark:text-yellow-400"
          title={t("provider.officialPartner")}
        >
          ⭐
        </span>
      )}

      <ProviderDataStateBadge provider={provider} />

      {isHermesReadOnly && (
        <span
          className="inline-flex items-center rounded-md bg-slate-200 px-1.5 py-0.5 text-[11px] font-semibold text-slate-700 dark:bg-slate-700/60 dark:text-slate-200"
          title={t("provider.managedByHermesHint")}
        >
          {t("provider.managedByHermes")}
        </span>
      )}
    </>
  );
}
