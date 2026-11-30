import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  useAnomalySettings,
  useDigest,
  useSaveAnomalySettings,
  useSaveDigest,
  useSaveWebhook,
  useWebhook,
} from "@/lib/query/usageControls";
import { useSettingsQuery } from "@/lib/query/queries";
import { useSaveSettingsMutation } from "@/lib/query/mutations";
import {
  usageControlsApi,
  type DigestFrequency,
} from "@/lib/api/usageControls";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { selectClass } from "./BudgetsPanel";

/** Activity kinds that can be forwarded to the webhook (CO-07). */
export const WEBHOOK_EVENTS = [
  "budget_threshold",
  "breaker_opened",
  "usage_digest",
  "usage_anomaly",
  "limit_reached",
  "failover_switched",
] as const;

const HOURS = Array.from({ length: 24 }, (_, h) => h);
const hourLabel = (h: number) => `${String(h).padStart(2, "0")}:00`;

function HourSelect({
  value,
  onChange,
  label,
}: {
  value: number;
  onChange: (h: number) => void;
  label: string;
}) {
  return (
    <select
      aria-label={label}
      className={selectClass}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
    >
      {HOURS.map((h) => (
        <option key={h} value={h}>
          {hourLabel(h)}
        </option>
      ))}
    </select>
  );
}

function Section({
  title,
  description,
  children,
}: {
  title: string;
  description: string;
  children: React.ReactNode;
}) {
  return (
    <section className="space-y-2 rounded-lg border border-border/60 p-3">
      <div>
        <h4 className="text-sm font-semibold">{title}</h4>
        <p className="text-xs text-muted-foreground">{description}</p>
      </div>
      {children}
    </section>
  );
}

/** CO-07 webhook, CO-08 digest + quiet hours, CO-09 anomaly detection. */
export function AlertsPanel() {
  const { t } = useTranslation();
  const { data: webhook } = useWebhook();
  const saveWebhook = useSaveWebhook();
  const { data: digest } = useDigest();
  const saveDigest = useSaveDigest();
  const { data: anomaly } = useAnomalySettings();
  const saveAnomaly = useSaveAnomalySettings();
  const { data: settings } = useSettingsQuery();
  const saveSettings = useSaveSettingsMutation();

  const [url, setUrl] = useState("");
  const [secret, setSecret] = useState("");
  const [testing, setTesting] = useState(false);
  useEffect(() => {
    if (webhook) setUrl(webhook.url);
  }, [webhook]);

  const events = new Set(webhook?.events ?? []);
  const saveHook = (patch: {
    enabled?: boolean;
    events?: string[];
    secret?: string;
  }) => {
    if (!webhook) return;
    saveWebhook.mutate(
      {
        enabled: patch.enabled ?? webhook.enabled,
        url: url.trim(),
        events: patch.events ?? webhook.events,
        secret: patch.secret,
      },
      { onSuccess: () => setSecret("") },
    );
  };
  const toggleEvent = (event: string, on: boolean) => {
    const next = new Set(events);
    if (on) next.add(event);
    else next.delete(event);
    saveHook({ events: WEBHOOK_EVENTS.filter((e) => next.has(e)) });
  };
  const test = async () => {
    setTesting(true);
    try {
      await usageControlsApi.testWebhook();
      toast.success(t("usage.alerts.webhook.testOk"));
    } catch (error) {
      toast.error(
        t("usage.alerts.webhook.testFailed", {
          error: extractErrorMessage(error),
        }),
      );
    } finally {
      setTesting(false);
    }
  };

  const quiet = settings?.notificationQuietHours ?? {
    enabled: false,
    startHour: 22,
    endHour: 7,
  };
  const saveQuiet = (patch: Partial<typeof quiet>) => {
    if (!settings) return;
    saveSettings.mutate({
      ...settings,
      notificationQuietHours: { ...quiet, ...patch },
    });
  };

  return (
    <div className="space-y-4" data-testid="alerts-panel">
      <Section
        title={t("usage.alerts.webhook.title")}
        description={t("usage.alerts.webhook.description")}
      >
        <div className="flex items-center gap-2">
          <Switch
            aria-label={t("usage.alerts.webhook.enabled")}
            checked={webhook?.enabled ?? false}
            disabled={!webhook || saveWebhook.isPending || url.trim() === ""}
            onCheckedChange={(enabled) => saveHook({ enabled })}
          />
          <Input
            aria-label={t("usage.alerts.webhook.url")}
            placeholder="https://example.com/hooks/cc-switch"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onBlur={() => {
              if (webhook && url.trim() !== webhook.url) saveHook({});
            }}
          />
        </div>
        <div className="flex items-center gap-2">
          <Input
            type="password"
            aria-label={t("usage.alerts.webhook.secret")}
            placeholder={
              webhook?.hasSecret
                ? t("usage.alerts.webhook.secretSet")
                : t("usage.alerts.webhook.secretPlaceholder")
            }
            value={secret}
            onChange={(e) => setSecret(e.target.value)}
          />
          <Button
            variant="outline"
            size="sm"
            disabled={secret === "" || saveWebhook.isPending}
            onClick={() => saveHook({ secret })}
          >
            {t("usage.alerts.webhook.saveSecret")}
          </Button>
          {webhook?.hasSecret && (
            <Button
              variant="ghost"
              size="sm"
              disabled={saveWebhook.isPending}
              onClick={() => saveHook({ secret: "" })}
            >
              {t("usage.alerts.webhook.removeSecret")}
            </Button>
          )}
        </div>
        <div className="grid grid-cols-2 gap-x-3 gap-y-1">
          {WEBHOOK_EVENTS.map((event) => (
            <label
              key={event}
              className="flex items-center gap-1.5 text-xs text-muted-foreground"
            >
              <input
                type="checkbox"
                aria-label={t(`activity.kindLabels.${event}`)}
                checked={events.has(event)}
                disabled={!webhook || saveWebhook.isPending}
                onChange={(e) => toggleEvent(event, e.target.checked)}
              />
              {t(`activity.kindLabels.${event}`)}
            </label>
          ))}
        </div>
        <Button
          variant="outline"
          size="sm"
          disabled={!webhook?.enabled || testing}
          onClick={test}
        >
          {t("usage.alerts.webhook.test")}
        </Button>
      </Section>

      <Section
        title={t("usage.alerts.digest.title")}
        description={t("usage.alerts.digest.description")}
      >
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <Switch
            aria-label={t("usage.alerts.digest.enabled")}
            checked={digest?.enabled ?? false}
            disabled={!digest || saveDigest.isPending}
            onCheckedChange={(enabled) =>
              digest && saveDigest.mutate({ ...digest, enabled })
            }
          />
          <select
            aria-label={t("usage.alerts.digest.frequency")}
            className={selectClass}
            value={digest?.frequency ?? "daily"}
            disabled={!digest}
            onChange={(e) =>
              digest &&
              saveDigest.mutate({
                ...digest,
                frequency: e.target.value as DigestFrequency,
              })
            }
          >
            <option value="daily">{t("usage.alerts.digest.daily")}</option>
            <option value="weekly">{t("usage.alerts.digest.weekly")}</option>
          </select>
          <span className="text-xs text-muted-foreground">
            {t("usage.alerts.digest.after")}
          </span>
          <HourSelect
            label={t("usage.alerts.digest.hour")}
            value={digest?.hour ?? 9}
            onChange={(hour) =>
              digest && saveDigest.mutate({ ...digest, hour })
            }
          />
        </div>
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <Switch
            aria-label={t("usage.alerts.quiet.enabled")}
            checked={quiet.enabled}
            disabled={!settings || saveSettings.isPending}
            onCheckedChange={(enabled) => saveQuiet({ enabled })}
          />
          <span className={cn(!quiet.enabled && "text-muted-foreground")}>
            {t("usage.alerts.quiet.label")}
          </span>
          <HourSelect
            label={t("usage.alerts.quiet.start")}
            value={quiet.startHour}
            onChange={(startHour) => saveQuiet({ startHour })}
          />
          <span>–</span>
          <HourSelect
            label={t("usage.alerts.quiet.end")}
            value={quiet.endHour}
            onChange={(endHour) => saveQuiet({ endHour })}
          />
        </div>
        <p className="text-xs text-muted-foreground">
          {t("usage.alerts.quiet.help")}
        </p>
      </Section>

      <Section
        title={t("usage.alerts.anomaly.title")}
        description={t("usage.alerts.anomaly.description")}
      >
        <label className="flex items-center gap-2 text-sm">
          <Switch
            aria-label={t("usage.alerts.anomaly.enabled")}
            checked={anomaly?.enabled ?? true}
            disabled={!anomaly || saveAnomaly.isPending}
            onCheckedChange={(enabled) => saveAnomaly.mutate({ enabled })}
          />
          {t("usage.alerts.anomaly.enabled")}
        </label>
      </Section>
    </div>
  );
}
