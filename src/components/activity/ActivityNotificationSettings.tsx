import { useTranslation } from "react-i18next";

import { useSaveSettingsMutation } from "@/lib/query/mutations";
import { useSettingsQuery } from "@/lib/query/queries";
import type { ActivityKind } from "@/lib/api";

export const ACTIVITY_KINDS: ActivityKind[] = [
  "failover_switched",
  "breaker_opened",
  "limit_reached",
  "sync_failed",
  "sync_done",
  "migration_done",
  "import_done",
  "budget_threshold",
  "usage_digest",
  "usage_anomaly",
  "webhook_failed",
  "hook_failed",
  "sync_remote_applied",
  "key_rotated",
  "apply_rolled_back",
  "skill_updates_available",
  "secret_detected",
  "team_bundle_update",
  "team_bundle_invalid",
  "remote_action",
];

/** FEAT-15: choose which activity kinds also raise an OS notification. */
export function ActivityNotificationSettings() {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const save = useSaveSettingsMutation();
  const enabled = new Set(settings?.activityNotifications ?? []);

  const toggle = (kind: ActivityKind, on: boolean) => {
    if (!settings) return;
    const next = new Set(enabled);
    if (on) next.add(kind);
    else next.delete(kind);
    save.mutate({
      ...settings,
      activityNotifications: ACTIVITY_KINDS.filter((k) => next.has(k)),
    });
  };

  return (
    <div className="space-y-1 border-t px-3 py-2">
      <div className="text-xs font-medium">{t("activity.notifyTitle")}</div>
      <div className="grid grid-cols-2 gap-x-3 gap-y-1">
        {ACTIVITY_KINDS.map((kind) => (
          <label
            key={kind}
            className="flex items-center gap-1.5 text-xs text-muted-foreground"
          >
            <input
              type="checkbox"
              aria-label={t(`activity.kindLabels.${kind}`)}
              checked={enabled.has(kind)}
              disabled={!settings || save.isPending}
              onChange={(e) => toggle(kind, e.target.checked)}
            />
            {t(`activity.kindLabels.${kind}`)}
          </label>
        ))}
      </div>
    </div>
  );
}
