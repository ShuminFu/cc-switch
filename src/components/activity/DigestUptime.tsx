import { useTranslation } from "react-i18next";
import { UptimeBar } from "@/components/usage/UptimeBar";

/** One provider in a `usage_digest` payload (OB-07). */
interface DigestUptimeEntry {
  app: string;
  providerId: string;
  providerName: string;
  uptimePct: string;
  requests: number;
  days: Array<{ date: string; pct: number | null }>;
}

function entries(payload: unknown): DigestUptimeEntry[] {
  const list = (payload as { uptime?: unknown } | null)?.uptime;
  if (!Array.isArray(list)) return [];
  return list.filter(
    (e): e is DigestUptimeEntry =>
      typeof e === "object" &&
      e !== null &&
      typeof (e as DigestUptimeEntry).providerId === "string" &&
      Array.isArray((e as DigestUptimeEntry).days),
  );
}

/** Uptime of the busiest providers, with their 30-day bars, in a digest. */
export function DigestUptime({ payload }: { payload: unknown }) {
  const { t } = useTranslation();
  const list = entries(payload);
  if (list.length === 0) return null;
  return (
    <div className="mt-1 space-y-1" data-testid="digest-uptime">
      {list.map((e) => {
        const label = t("activity.digestUptime", {
          name: e.providerName || e.providerId,
          app: e.app,
          pct: e.uptimePct,
          requests: e.requests,
        });
        return (
          <div
            key={`${e.app}:${e.providerId}`}
            className="flex items-center gap-2 text-[11px] text-muted-foreground"
          >
            <UptimeBar
              label={label}
              days={e.days.map((d) => ({
                date: d.date,
                pct: d.pct,
                title:
                  d.pct === null
                    ? t("provider.uptime.noData", { date: d.date })
                    : `${d.date}: ${d.pct.toFixed(1)}%`,
              }))}
            />
            <span className="truncate">{label}</span>
          </div>
        );
      })}
    </div>
  );
}
