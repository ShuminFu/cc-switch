import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  useQuotaStatus,
  useQuotas,
  useSaveQuotas,
} from "@/lib/query/usageControls";
import { useProvidersQuery } from "@/lib/query/queries";
import type {
  ProviderQuota,
  QuotaWindow,
  QuotaWindowKind,
} from "@/lib/api/usageControls";
import { KNOWN_APP_TYPES, type AppType } from "@/types/usage";
import { cn } from "@/lib/utils";
import { selectClass } from "./BudgetsPanel";

const KINDS: QuotaWindowKind[] = ["rolling", "daily", "weekly"];
const WEEKDAYS = [0, 1, 2, 3, 4, 5, 6];

const optionalNumber = (text: string): number | null => {
  const n = Number(text);
  return text.trim() !== "" && Number.isInteger(n) && n > 0 ? n : null;
};

/** Short description of a window, e.g. "5h rolling" or "weekly, Mon 09:00". */
export function useWindowLabel() {
  const { t } = useTranslation();
  return (w: QuotaWindow) => {
    const hour = `${String(w.resetHour).padStart(2, "0")}:00`;
    if (w.kind === "rolling")
      return t("usage.quotas.rollingLabel", { hours: w.hours });
    if (w.kind === "daily") return t("usage.quotas.dailyLabel", { hour });
    return t("usage.quotas.weeklyLabel", {
      day: t(`usage.quotas.weekday.${w.resetWeekday}`),
      hour,
    });
  };
}

/** CO-06: token/request meters for subscription providers. */
export function QuotaPanel() {
  const { t, i18n } = useTranslation();
  const { data: quotas = [] } = useQuotas();
  const { data: statuses = [] } = useQuotaStatus();
  const save = useSaveQuotas();
  const label = useWindowLabel();
  const [app, setApp] = useState<AppType>("claude");
  const [providerId, setProviderId] = useState("");
  const [kind, setKind] = useState<QuotaWindowKind>("rolling");
  const [hours, setHours] = useState("5");
  const [weekday, setWeekday] = useState(0);
  const [resetHour, setResetHour] = useState("0");
  const [tokenLimit, setTokenLimit] = useState("");
  const [requestLimit, setRequestLimit] = useState("");
  const { data: providerData } = useProvidersQuery(app);
  const providers = Object.values(providerData?.providers ?? {});

  const draftWindow: QuotaWindow = {
    kind,
    hours: Number(hours) || 0,
    resetWeekday: weekday,
    resetHour: Math.min(23, Math.max(0, Number(resetHour) || 0)),
    tokenLimit: optionalNumber(tokenLimit),
    requestLimit: optionalNumber(requestLimit),
  };
  const canAdd =
    providerId !== "" &&
    (draftWindow.tokenLimit != null || draftWindow.requestLimit != null) &&
    (kind !== "rolling" ||
      (draftWindow.hours >= 1 && draftWindow.hours <= 744));

  const add = () => {
    const existing = quotas.find(
      (q) => q.app === app && q.providerId === providerId,
    );
    const next: ProviderQuota[] = existing
      ? quotas.map((q) =>
          q === existing ? { ...q, windows: [...q.windows, draftWindow] } : q,
        )
      : [...quotas, { app, providerId, windows: [draftWindow] }];
    save.mutate(next, {
      onSuccess: () => {
        setTokenLimit("");
        setRequestLimit("");
      },
    });
  };

  const removeWindow = (q: ProviderQuota, index: number) => {
    const next = quotas
      .map((item) =>
        item.app === q.app && item.providerId === q.providerId
          ? { ...item, windows: item.windows.filter((_, i) => i !== index) }
          : item,
      )
      .filter((item) => item.windows.length > 0);
    save.mutate(next);
  };

  const fmtTime = (ts: number) =>
    new Date(ts * 1000).toLocaleString(i18n.language, {
      weekday: "short",
      hour: "2-digit",
      minute: "2-digit",
    });

  return (
    <div className="space-y-4" data-testid="quota-panel">
      <p className="text-sm text-muted-foreground">
        {t("usage.quotas.description")}
      </p>
      {statuses.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("usage.quotas.empty")}
        </p>
      ) : (
        <ul className="space-y-3">
          {statuses.map((status) => {
            const quota = quotas.find(
              (q) => q.app === status.app && q.providerId === status.providerId,
            );
            return (
              <li
                key={`${status.app}:${status.providerId}`}
                className="rounded-lg border border-border/60 p-3 space-y-2"
              >
                <div className="font-medium">
                  {status.providerName}{" "}
                  <span className="text-xs text-muted-foreground">
                    {t(`usage.appFilter.${status.app}`)}
                  </span>
                </div>
                {status.windows.map((w, i) => {
                  const pct = w.percent ?? 0;
                  return (
                    <div key={i} className="space-y-1">
                      <div className="flex items-center justify-between text-xs">
                        <span>{label(w.window)}</span>
                        <span className="flex items-center gap-1">
                          {t("usage.quotas.usage", {
                            tokens: w.tokens.toLocaleString(),
                            tokenLimit:
                              w.window.tokenLimit?.toLocaleString() ?? "∞",
                            requests: w.requests.toLocaleString(),
                            requestLimit:
                              w.window.requestLimit?.toLocaleString() ?? "∞",
                          })}
                          {quota && (
                            <Button
                              variant="ghost"
                              size="icon"
                              className="h-6 w-6"
                              aria-label={t("usage.quotas.remove")}
                              onClick={() => removeWindow(quota, i)}
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </Button>
                          )}
                        </span>
                      </div>
                      <div
                        className="h-2 w-full overflow-hidden rounded-full bg-muted"
                        role="progressbar"
                        aria-label={label(w.window)}
                        aria-valuenow={Math.round(pct)}
                        aria-valuemin={0}
                        aria-valuemax={100}
                      >
                        <div
                          className={cn(
                            "h-full",
                            pct >= 100
                              ? "bg-red-500"
                              : pct >= 80
                                ? "bg-amber-500"
                                : "bg-blue-500",
                          )}
                          style={{ width: `${Math.min(pct, 100)}%` }}
                        />
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {t("usage.quotas.resetsAt", {
                          time: fmtTime(w.resetsAt),
                        })}
                      </div>
                    </div>
                  );
                })}
              </li>
            );
          })}
        </ul>
      )}

      <div className="grid gap-2 sm:grid-cols-4 items-end rounded-lg border border-dashed border-border/60 p-3">
        <label className="space-y-1 text-xs">
          <span>{t("usage.budgets.app")}</span>
          <select
            className={cn(selectClass, "w-full")}
            value={app}
            onChange={(e) => {
              setApp(e.target.value as AppType);
              setProviderId("");
            }}
          >
            {KNOWN_APP_TYPES.map((a) => (
              <option key={a} value={a}>
                {t(`usage.appFilter.${a}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("usage.budgets.provider")}</span>
          <select
            className={cn(selectClass, "w-full")}
            value={providerId}
            onChange={(e) => setProviderId(e.target.value)}
          >
            <option value="">{t("usage.budgets.chooseProvider")}</option>
            {providers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("usage.quotas.window")}</span>
          <select
            className={cn(selectClass, "w-full")}
            value={kind}
            onChange={(e) => setKind(e.target.value as QuotaWindowKind)}
          >
            {KINDS.map((k) => (
              <option key={k} value={k}>
                {t(`usage.quotas.kind.${k}`)}
              </option>
            ))}
          </select>
        </label>
        {kind === "rolling" ? (
          <label className="space-y-1 text-xs">
            <span>{t("usage.quotas.hours")}</span>
            <Input
              type="number"
              min="1"
              value={hours}
              onChange={(e) => setHours(e.target.value)}
            />
          </label>
        ) : (
          <label className="space-y-1 text-xs">
            <span>{t("usage.quotas.resetHour")}</span>
            <Input
              type="number"
              min="0"
              max="23"
              value={resetHour}
              onChange={(e) => setResetHour(e.target.value)}
            />
          </label>
        )}
        {kind === "weekly" && (
          <label className="space-y-1 text-xs">
            <span>{t("usage.quotas.resetDay")}</span>
            <select
              className={cn(selectClass, "w-full")}
              value={weekday}
              onChange={(e) => setWeekday(Number(e.target.value))}
            >
              {WEEKDAYS.map((d) => (
                <option key={d} value={d}>
                  {t(`usage.quotas.weekday.${d}`)}
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="space-y-1 text-xs">
          <span>{t("usage.quotas.tokenLimit")}</span>
          <Input
            type="number"
            min="1"
            value={tokenLimit}
            onChange={(e) => setTokenLimit(e.target.value)}
          />
        </label>
        <label className="space-y-1 text-xs">
          <span>{t("usage.quotas.requestLimit")}</span>
          <Input
            type="number"
            min="1"
            value={requestLimit}
            onChange={(e) => setRequestLimit(e.target.value)}
          />
        </label>
        <Button
          onClick={add}
          disabled={!canAdd || save.isPending}
          className="gap-1"
        >
          <Plus className="h-4 w-4" />
          {t("usage.quotas.add")}
        </Button>
      </div>
    </div>
  );
}
