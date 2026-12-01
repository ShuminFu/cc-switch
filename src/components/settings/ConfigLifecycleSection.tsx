/**
 * Settings → Advanced → Configuration lifecycle (CCS-715/716/717/723).
 */
import { useTranslation } from "react-i18next";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { SettingsFormState } from "@/hooks/useSettings";
import type { SwitchPreviewMode } from "@/types";
import { SwitchHistoryTimeline } from "./SwitchHistoryTimeline";
import { ProjectBindingsSection } from "./ProjectBindingsSection";
import { TeamBundlesSection } from "./TeamBundlesSection";
import { TrustedKeysSection } from "./TrustedKeysSection";

interface ConfigLifecycleSectionProps {
  settings: SettingsFormState;
  onAutoSave: (updates: Partial<SettingsFormState>) => unknown;
}

const PREVIEW_MODES: { value: SwitchPreviewMode; labelKey: string }[] = [
  { value: "always", labelKey: "settings.lifecycle.previewAlways" },
  { value: "firstSwitch", labelKey: "settings.lifecycle.previewFirstSwitch" },
  { value: "never", labelKey: "settings.lifecycle.previewNever" },
];

export function ConfigLifecycleSection({
  settings,
  onAutoSave,
}: ConfigLifecycleSectionProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-6">
      <div
        data-settings-anchor="switchPreview"
        className="flex flex-wrap items-center justify-between gap-3"
      >
        <div className="space-y-1">
          <Label htmlFor="switch-preview-mode">
            {t("settings.lifecycle.switchPreview")}
          </Label>
          <p className="text-xs text-muted-foreground">
            {t("settings.lifecycle.switchPreviewHint")}
          </p>
        </div>
        <Select
          value={settings.switchPreviewMode ?? "never"}
          onValueChange={(value) =>
            void onAutoSave({ switchPreviewMode: value as SwitchPreviewMode })
          }
        >
          <SelectTrigger id="switch-preview-mode" className="w-64">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {PREVIEW_MODES.map((mode) => (
              <SelectItem key={mode.value} value={mode.value}>
                {t(mode.labelKey)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      <ProjectBindingsSection />

      <div
        data-settings-anchor="mcpHealthInterval"
        className="flex flex-wrap items-center justify-between gap-3"
      >
        <div className="space-y-1">
          <Label htmlFor="mcp-health-interval">
            {t("settings.lifecycle.mcpHealth")}
          </Label>
          <p className="text-xs text-muted-foreground">
            {t("settings.lifecycle.mcpHealthHint")}
          </p>
        </div>
        <Select
          value={String(settings.mcpHealthCheckIntervalMinutes ?? 0)}
          onValueChange={(value) =>
            void onAutoSave({ mcpHealthCheckIntervalMinutes: Number(value) })
          }
        >
          <SelectTrigger id="mcp-health-interval" className="w-40">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {[0, 15, 60, 360].map((minutes) => (
              <SelectItem key={minutes} value={String(minutes)}>
                {minutes === 0
                  ? t("settings.lifecycle.healthOff")
                  : t("settings.lifecycle.healthEvery", { count: minutes })}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      <TeamBundlesSection />

      <TrustedKeysSection />

      <SwitchHistoryTimeline
        retain={settings.switchHistoryRetain}
        onRetainChange={(switchHistoryRetain) =>
          void onAutoSave({ switchHistoryRetain })
        }
      />
    </div>
  );
}
