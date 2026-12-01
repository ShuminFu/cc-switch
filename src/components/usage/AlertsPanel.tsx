import { useTranslation } from "react-i18next";
import { Switch } from "@/components/ui/switch";
import {
  useAnomalySettings,
  useDigest,
  useSaveAnomalySettings,
  useSaveDigest,
} from "@/lib/query/usageControls";
import { useSettingsQuery } from "@/lib/query/queries";
import { useSaveSettingsMutation } from "@/lib/query/mutations";
import { type DigestFrequency } from "@/lib/api/usageControls";
import { cn } from "@/lib/utils";
import { selectClass } from "./BudgetsPanel";
import { WebhookSection } from "./WebhookSection";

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
  const { data: digest } = useDigest();
  const saveDigest = useSaveDigest();
  const { data: anomaly } = useAnomalySettings();
  const saveAnomaly = useSaveAnomalySettings();
  const { data: settings } = useSettingsQuery();
  const saveSettings = useSaveSettingsMutation();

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
        <WebhookSection />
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
