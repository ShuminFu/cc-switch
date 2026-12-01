import { Suspense, lazy, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useProvidersQuery } from "@/lib/query/queries";
import type { AppId } from "@/lib/api";
import { BalanceThresholdsPanel } from "./BalanceThresholdsPanel";
import { BudgetPanel } from "./BudgetPanel";
import { LimitsPanel } from "./LimitsPanel";
import { ProviderCooldowns } from "./ProviderCooldowns";
import { RateLimitHeaders } from "./RateLimitHeaders";
import { RetryPolicyPanel } from "./RetryPolicyPanel";
import { RoutingJournal } from "./RoutingJournal";
import { RulesEditor } from "./RulesEditor";
import { StrategyPanel } from "./StrategyPanel";

// CCS-712: the shadow / A-B panel is loaded only when the routing panel is.
const ShadowPanel = lazy(() => import("./ShadowPanel"));

export interface RoutingPanelProps {
  appType: AppId;
  proxyRunning: boolean;
}

function Section({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: React.ReactNode;
}) {
  return (
    <section className="space-y-2">
      <div>
        <h4 className="text-sm font-semibold">{title}</h4>
        {description && (
          <p className="text-xs text-muted-foreground">{description}</p>
        )}
      </div>
      {children}
    </section>
  );
}

/**
 * Routing policy of one app (lazy-loaded into the proxy settings): model
 * routing rules (CCS-702), load-balancing strategy (CCS-703), retry policy (CCS-706), provider limits (CCS-705), balance thresholds (CCS-1307), shadow / A-B routing (CCS-712), spend budgets (CCS-701), cooldowns (CCS-704), quota headers (CCS-714) and the explained routing journal.
 */
export default function RoutingPanel({
  appType,
  proxyRunning,
}: RoutingPanelProps) {
  const { t } = useTranslation();
  const { data } = useProvidersQuery(appType);
  const providerNames = useMemo(
    () =>
      Object.fromEntries(
        Object.values(data?.providers ?? {}).map((p) => [p.id, p.name]),
      ),
    [data],
  );
  const providerList = useMemo(
    () =>
      Object.values(data?.providers ?? {}).map((p) => ({
        id: p.id,
        name: p.name,
      })),
    [data],
  );
  return (
    <div className="space-y-6">
      <Section
        title={t("routing.rules.title")}
        description={t("routing.rules.description")}
      >
        <RulesEditor appType={appType} providers={providerList} />
      </Section>
      <Section
        title={t("routing.strategy.title")}
        description={t("routing.strategy.description")}
      >
        <StrategyPanel appType={appType} providers={providerList} />
      </Section>
      <Section
        title={t("routing.retry.title")}
        description={t("routing.retry.description")}
      >
        <RetryPolicyPanel appType={appType} />
      </Section>
      <Section
        title={t("routing.limits.title")}
        description={t("routing.limits.description")}
      >
        <LimitsPanel
          appType={appType}
          providers={providerList}
          proxyRunning={proxyRunning}
        />
      </Section>
      <Section
        title={t("routing.balance.title")}
        description={t("routing.balance.description")}
      >
        <BalanceThresholdsPanel appType={appType} providers={providerList} />
      </Section>
      <Section
        title={t("routing.shadow.title")}
        description={t("routing.shadow.description")}
      >
        <Suspense fallback={null}>
          <ShadowPanel
            appType={appType}
            providers={providerList}
            proxyRunning={proxyRunning}
          />
        </Suspense>
      </Section>
      <Section
        title={t("routing.budget.title")}
        description={t("routing.budget.description")}
      >
        <BudgetPanel appType={appType} />
      </Section>
      <Section
        title={t("routing.cooldowns.title")}
        description={t("routing.cooldowns.description")}
      >
        <ProviderCooldowns
          appType={appType}
          providerNames={providerNames}
          proxyRunning={proxyRunning}
        />
      </Section>
      <Section
        title={t("routing.rateLimits.title")}
        description={t("routing.rateLimits.description")}
      >
        <RateLimitHeaders
          appType={appType}
          providerNames={providerNames}
          proxyRunning={proxyRunning}
        />
      </Section>
      <Section
        title={t("routing.journal.title")}
        description={t("routing.journal.description")}
      >
        <RoutingJournal appType={appType} proxyRunning={proxyRunning} />
      </Section>
    </div>
  );
}
