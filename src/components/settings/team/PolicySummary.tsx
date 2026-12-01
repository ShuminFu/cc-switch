import { Lock } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { TeamPolicy } from "@/lib/api/collab";

/** CL-02: what a team policy requires (shown before applying a bundle). */
export function PolicySummary({ policy }: { policy: TeamPolicy }) {
  const { t } = useTranslation();
  const rules = Object.values(policy.routingRules ?? {}).flatMap(
    (list) => list ?? [],
  );
  const proxy = policy.proxy;
  const proxyFields = proxy
    ? [
        proxy.listenAddress != null &&
          `${t("teamSync.policy.listenAddress")}: ${proxy.listenAddress}`,
        proxy.listenPort != null &&
          `${t("teamSync.policy.listenPort")}: ${proxy.listenPort}`,
        proxy.enableLogging != null &&
          `${t("teamSync.policy.enableLogging")}: ${String(proxy.enableLogging)}`,
        ...Object.entries(proxy.autoFailover ?? {}).map(
          ([app, on]) =>
            `${t("teamSync.policy.autoFailover", { app })}: ${String(on)}`,
        ),
      ].filter((v): v is string => typeof v === "string")
    : [];

  return (
    <div
      className="space-y-1 rounded-lg border border-violet-500/40 bg-violet-500/5 p-3 text-xs"
      data-testid="policy-summary"
    >
      <p className="flex items-center gap-1 font-medium">
        <Lock className="size-3.5" />
        {t("teamSync.policy.summaryTitle")}
      </p>
      {policy.allowedBaseUrls.length > 0 && (
        <p>
          {t("teamSync.policy.allowedBaseUrls")}:{" "}
          <span className="font-mono">{policy.allowedBaseUrls.join(", ")}</span>
        </p>
      )}
      {policy.budgets.length > 0 && (
        <p>
          {t("teamSync.policy.budgets")}:{" "}
          {policy.budgets.map((b) => b.name).join(", ")}
        </p>
      )}
      {rules.length > 0 && (
        <p>
          {t("teamSync.policy.routingRules")}:{" "}
          {rules.map((r) => r.name).join(", ")}
        </p>
      )}
      {proxyFields.length > 0 && (
        <p>
          {t("teamSync.policy.proxy")}: {proxyFields.join(" · ")}
        </p>
      )}
      <p className="text-muted-foreground">{t("teamSync.policy.lockNote")}</p>
    </div>
  );
}
