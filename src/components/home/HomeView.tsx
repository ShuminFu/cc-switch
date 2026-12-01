import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  ArrowUpCircle,
  ChevronRight,
  FileWarning,
  Radio,
  Wallet,
} from "lucide-react";
import type { VisibleApps } from "@/types";
import { APP_IDS } from "@/config/appIds";
import { homeApi, type AppId, type HomeOverview } from "@/lib/api";
import { useUpdate } from "@/contexts/UpdateContext";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { cn } from "@/lib/utils";
import { fmtUsd } from "@/components/usage/format";
import type { View } from "@/components/app/views";

export const homeOverviewKey = ["homeOverview"] as const;

/** Events after which the overview is stale (all are emitted already). */
const REFRESH_EVENTS = [
  "provider-switched",
  "proxy-state-changed",
  "usage-log-recorded",
  "live-config-drift",
];

export interface HomeViewProps {
  visibleApps: VisibleApps;
  navigate: (view: View) => void;
  openSettings: (tab: string) => void;
  switchApp: (app: AppId) => void;
}

/** One-query load of the overview, refreshed on backend events. */
export function useHomeOverview() {
  const queryClient = useQueryClient();
  const refresh = () =>
    void queryClient.invalidateQueries({ queryKey: homeOverviewKey });
  useTauriEvent(REFRESH_EVENTS[0], refresh);
  useTauriEvent(REFRESH_EVENTS[1], refresh);
  useTauriEvent(REFRESH_EVENTS[2], refresh);
  useTauriEvent(REFRESH_EVENTS[3], refresh);
  return useQuery<HomeOverview>({
    queryKey: homeOverviewKey,
    queryFn: () => homeApi.getOverview(),
    refetchInterval: 60_000,
  });
}

function Card({
  title,
  icon,
  onOpen,
  openLabel,
  children,
  testId,
}: {
  title: string;
  icon: ReactNode;
  onOpen: () => void;
  openLabel: string;
  children: ReactNode;
  testId: string;
}) {
  return (
    <section
      className="flex flex-col rounded-xl border border-border/60 bg-card p-4"
      aria-label={title}
      data-testid={testId}
    >
      <div className="mb-3 flex items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 text-sm font-semibold">
          {icon}
          {title}
        </h2>
        <button
          type="button"
          onClick={onOpen}
          className="flex items-center gap-0.5 rounded text-xs text-primary hover:underline"
        >
          {openLabel}
          <ChevronRight className="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </div>
      <div className="flex-1 text-sm">{children}</div>
    </section>
  );
}

/**
 * AX-05: optional start view. Current provider per app, proxy and breaker
 * state, today's spend against the budgets, drift and update notices; every
 * card links to the screen that manages it.
 */
export function HomeView({
  visibleApps,
  navigate,
  openSettings,
  switchApp,
}: HomeViewProps) {
  const { t, i18n } = useTranslation();
  const { data, isLoading, isError } = useHomeOverview();
  const { hasUpdate, updateInfo } = useUpdate();
  const locale = i18n.resolvedLanguage || i18n.language || "en";

  const openApp = (app: AppId) => {
    switchApp(app);
    navigate("providers");
  };

  if (isLoading) {
    return (
      <div className="px-6 py-8 text-sm text-muted-foreground" role="status">
        {t("common.loading")}
      </div>
    );
  }
  if (isError || !data) {
    return (
      <div className="px-6 py-8 text-sm text-muted-foreground" role="alert">
        {t("home.loadFailed")}
      </div>
    );
  }

  const apps = data.apps.filter(
    (a) =>
      (APP_IDS as readonly string[]).includes(a.app) &&
      visibleApps[a.app as AppId] !== false,
  );
  const driftApps = [...new Set(data.drifts.map((d) => d.app))];

  return (
    <div className="mx-auto w-full max-w-5xl space-y-4 px-6 py-4">
      <section aria-label={t("home.appsTitle")}>
        <h2 className="mb-2 text-sm font-semibold text-muted-foreground">
          {t("home.appsTitle")}
        </h2>
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(12rem,1fr))] gap-3">
          {apps.map((app) => (
            <li key={app.app}>
              <button
                type="button"
                onClick={() => openApp(app.app as AppId)}
                data-testid={`home-app-${app.app}`}
                className="flex w-full flex-col items-start gap-1 rounded-xl border border-border/60 bg-card p-3 text-left hover:border-primary/50 hover:bg-muted/40"
              >
                <span className="flex w-full items-center justify-between gap-2 text-sm font-medium">
                  {t(`apps.${app.app}`)}
                  {app.takeover && (
                    <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] text-emerald-700 dark:text-emerald-300">
                      {t("home.viaProxy")}
                    </span>
                  )}
                </span>
                <span className="w-full truncate text-xs text-muted-foreground">
                  {app.additive
                    ? t("home.providerCount", { count: app.providerCount })
                    : (app.currentProviderName ??
                      app.currentProviderId ??
                      t("home.noProvider"))}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </section>

      <div className="grid gap-3 md:grid-cols-2">
        <Card
          testId="home-card-proxy"
          title={t("home.proxyTitle")}
          icon={<Radio className="h-4 w-4 text-primary" />}
          onOpen={() => openSettings("proxy")}
          openLabel={t("home.openProxy")}
        >
          <p
            className={cn(
              "font-medium",
              data.proxy.running
                ? "text-emerald-700 dark:text-emerald-300"
                : "text-muted-foreground",
            )}
          >
            {data.proxy.running
              ? t("home.proxyRunning", {
                  address: `${data.proxy.address}:${data.proxy.port}`,
                })
              : t("home.proxyStopped")}
          </p>
          {data.proxy.running && (
            <p className="text-xs text-muted-foreground">
              {t("home.proxyStats", {
                requests: data.proxy.totalRequests.toLocaleString(locale),
                rate: data.proxy.successRate.toFixed(1),
              })}
            </p>
          )}
          {data.proxy.alerts.length > 0 ? (
            <ul className="mt-2 space-y-1">
              {data.proxy.alerts.map((alert) => (
                <li
                  key={`${alert.app}:${alert.providerId}`}
                  className="flex items-center gap-1.5 text-xs text-amber-700 dark:text-amber-300"
                >
                  <AlertTriangle
                    className="h-3.5 w-3.5 shrink-0"
                    aria-hidden="true"
                  />
                  {t("home.breakerAlert", {
                    provider: alert.providerName,
                    app: t(`apps.${alert.app}`),
                    state: t(`home.state.${alert.state}`),
                  })}
                </li>
              ))}
            </ul>
          ) : (
            data.proxy.running && (
              <p className="mt-2 text-xs text-muted-foreground">
                {t("home.allHealthy")}
              </p>
            )
          )}
        </Card>

        <Card
          testId="home-card-spend"
          title={t("home.spendTitle")}
          icon={<Wallet className="h-4 w-4 text-primary" />}
          onOpen={() => openSettings("usage")}
          openLabel={t("home.openUsage")}
        >
          <p className="text-2xl font-semibold tabular-nums">
            {fmtUsd(data.todaySpendUsd, 2)}
          </p>
          {data.budgets.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              {t("home.noBudgets")}
            </p>
          ) : (
            <ul className="mt-2 space-y-2">
              {data.budgets.map((status) => (
                <li key={status.budget.id} className="space-y-0.5">
                  <div className="flex justify-between gap-2 text-xs">
                    <span className="truncate">{status.budget.name}</span>
                    <span className="tabular-nums text-muted-foreground">
                      {fmtUsd(status.spentUsd, 2)} /{" "}
                      {fmtUsd(status.budget.amountUsd, 2)}
                    </span>
                  </div>
                  <div
                    className="h-1.5 overflow-hidden rounded bg-muted"
                    role="progressbar"
                    aria-label={status.budget.name}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.min(100, Math.round(status.percent))}
                  >
                    <div
                      className={cn(
                        "h-full",
                        status.exceeded
                          ? "bg-red-500"
                          : status.percent >= 80
                            ? "bg-amber-500"
                            : "bg-primary",
                      )}
                      style={{ width: `${Math.min(100, status.percent)}%` }}
                    />
                  </div>
                </li>
              ))}
            </ul>
          )}
        </Card>

        {driftApps.length > 0 && (
          <Card
            testId="home-card-drift"
            title={t("home.driftTitle")}
            icon={<FileWarning className="h-4 w-4 text-amber-500" />}
            onOpen={() => openApp(driftApps[0] as AppId)}
            openLabel={t("home.openDrift")}
          >
            <p className="text-xs text-muted-foreground">
              {t("home.driftBody", {
                apps: driftApps.map((a) => t(`apps.${a}`)).join(", "),
              })}
            </p>
          </Card>
        )}

        {hasUpdate && updateInfo && (
          <Card
            testId="home-card-update"
            title={t("home.updateTitle")}
            icon={<ArrowUpCircle className="h-4 w-4 text-primary" />}
            onOpen={() => openSettings("about")}
            openLabel={t("home.openUpdate")}
          >
            <p className="text-xs text-muted-foreground">
              {t("home.updateBody", { version: updateInfo.availableVersion })}
            </p>
          </Card>
        )}
      </div>
    </div>
  );
}

export default HomeView;
