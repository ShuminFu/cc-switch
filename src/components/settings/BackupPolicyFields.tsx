/** Automatic backup interval and retention (split from BackupListSection). */
import { useTranslation } from "react-i18next";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Label } from "@/components/ui/label";

const INTERVAL_HOURS = [6, 12, 24, 48];
const RETAIN_COUNTS = [3, 5, 10, 15, 20, 30, 50];

export function BackupPolicyFields({
  backupIntervalHours,
  backupRetainCount,
  onChange,
}: {
  backupIntervalHours?: number;
  backupRetainCount?: number;
  onChange: (updates: {
    backupIntervalHours?: number;
    backupRetainCount?: number;
  }) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="grid grid-cols-2 gap-4">
      <div className="space-y-2">
        <Label className="text-sm">
          {t("settings.backupManager.intervalLabel")}
        </Label>
        <Select
          value={String(backupIntervalHours ?? 24)}
          onValueChange={(v) => onChange({ backupIntervalHours: Number(v) })}
        >
          <SelectTrigger
            aria-label={t("settings.backupManager.intervalLabel")}
            className="h-9"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="0">
              {t("settings.backupManager.intervalDisabled")}
            </SelectItem>
            {INTERVAL_HOURS.map((hours) => (
              <SelectItem key={hours} value={String(hours)}>
                {t("settings.backupManager.intervalHours", { hours })}
              </SelectItem>
            ))}
            <SelectItem value="168">
              {t("settings.backupManager.intervalDays", { days: 7 })}
            </SelectItem>
          </SelectContent>
        </Select>
      </div>

      <div className="space-y-2">
        <Label className="text-sm">
          {t("settings.backupManager.retainLabel")}
        </Label>
        <Select
          value={String(backupRetainCount ?? 10)}
          onValueChange={(v) => onChange({ backupRetainCount: Number(v) })}
        >
          <SelectTrigger
            aria-label={t("settings.backupManager.retainLabel")}
            className="h-9"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {RETAIN_COUNTS.map((n) => (
              <SelectItem key={n} value={String(n)}>
                {n}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <p
          className="text-xs text-muted-foreground"
          data-testid="backup-retain-hint"
        >
          {t("settings.backupManager.retainHint")}
        </p>
      </div>
    </div>
  );
}
