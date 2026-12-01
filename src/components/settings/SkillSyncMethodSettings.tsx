import { useId } from "react";
import { useTranslation } from "react-i18next";
import { SegmentedControl } from "@/components/ui/segmented-control";
import type { SkillSyncMethod } from "@/types";

export interface SkillSyncMethodSettingsProps {
  value: SkillSyncMethod;
  onChange: (value: SkillSyncMethod) => void;
}

export function SkillSyncMethodSettings({
  value,
  onChange,
}: SkillSyncMethodSettingsProps) {
  const { t } = useTranslation();
  const titleId = useId();

  // Handle default values: undefined or "auto" defaults to symlink display
  const displayValue = value === "copy" ? "copy" : "symlink";

  return (
    <section className="space-y-2" data-settings-anchor="skillSync">
      <header className="space-y-1">
        <h3 id={titleId} className="text-sm font-medium">
          {t("settings.skillSync.title")}
        </h3>
        <p className="text-xs text-muted-foreground">
          {t("settings.skillSync.description")}
        </p>
      </header>
      <SegmentedControl
        labelledBy={titleId}
        value={displayValue}
        onChange={onChange}
        options={[
          { value: "symlink", label: t("settings.skillSync.symlink") },
          { value: "copy", label: t("settings.skillSync.copy") },
        ]}
      />
      {displayValue === "symlink" && (
        <p className="text-xs text-muted-foreground">
          {t("settings.skillSync.symlinkHint")}
        </p>
      )}
    </section>
  );
}
