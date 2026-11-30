import { useTranslation } from "react-i18next";
import { BALANCE_PROVIDERS } from "../templates";

/** GitHub Copilot template: authenticates automatically, no script. */
export function CopilotMode() {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 border-t border-white/10 pt-3">
      <p className="text-sm text-muted-foreground">
        {t("usageScript.copilotAutoAuth")}
      </p>
    </div>
  );
}

/** Official balance template: shows which balance providers match. */
export function BalanceMode({ baseUrl }: { baseUrl: string | undefined }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-3 border-t border-white/10 pt-3">
      <p className="text-sm text-muted-foreground">
        {t("usageScript.balanceHint")}
      </p>
      <div className="flex gap-2 flex-wrap">
        {BALANCE_PROVIDERS.filter((bp) => bp.pattern.test(baseUrl || "")).map(
          (bp) => (
            <span
              key={bp.id}
              className="inline-flex items-center px-2.5 py-1 rounded-md bg-primary/10 text-primary text-xs font-medium"
            >
              {bp.label}
            </span>
          ),
        )}
      </div>
    </div>
  );
}

/** Official subscription template: uses CLI/OAuth credentials. */
export function OfficialSubscriptionMode() {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 border-t border-white/10 pt-3">
      <p className="text-sm text-muted-foreground">
        {t("usageScript.officialSubscriptionHint")}
      </p>
    </div>
  );
}
