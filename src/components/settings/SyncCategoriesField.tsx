import { useTranslation } from "react-i18next";
import { ListChecks } from "lucide-react";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import type { SyncCategories } from "@/lib/api/bindings/settings";

export type { SyncCategories };

export const DEFAULT_SYNC_CATEGORIES: SyncCategories = {
  providers: true,
  mcp: true,
  prompts: true,
  skills: true,
  profiles: true,
  proxy: true,
  usage: false,
};

const CONFIG_KEYS = [
  "providers",
  "mcp",
  "prompts",
  "skills",
  "profiles",
  "proxy",
] as const;

interface SyncCategoriesFieldProps {
  value?: SyncCategories | null;
  onSave: (value: SyncCategories) => void;
}

/**
 * Selective sync (SYNC-F2): which categories this device uploads and accepts.
 * A category that is off is neither uploaded nor overwritten on download.
 */
export function SyncCategoriesField({
  value,
  onSave,
}: SyncCategoriesFieldProps) {
  const { t } = useTranslation();
  const current: SyncCategories = { ...DEFAULT_SYNC_CATEGORIES, ...value };
  const partial = CONFIG_KEYS.some((key) => !current[key]);

  return (
    <div className="mt-6 space-y-2 border-t border-border/50 pt-4">
      <Label className="flex items-center gap-2">
        <ListChecks className="h-4 w-4" />
        {t("settings.syncCategories.label")}
      </Label>
      <div className="grid grid-cols-2 gap-x-6 gap-y-2">
        {CONFIG_KEYS.map((key) => (
          <div key={key} className="flex items-center justify-between gap-3">
            <Label htmlFor={`sync-cat-${key}`} className="text-xs font-normal">
              {t(`settings.syncCategories.${key}`)}
            </Label>
            <Switch
              id={`sync-cat-${key}`}
              checked={current[key]}
              onCheckedChange={(checked) =>
                onSave({ ...current, [key]: checked })
              }
            />
          </div>
        ))}
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.syncCategories.hint")}
      </p>
      <div className="flex items-center justify-between gap-3 pt-2">
        <Label htmlFor="sync-cat-usage" className="text-xs font-normal">
          {t("settings.syncCategories.usage")}
        </Label>
        <Switch
          id="sync-cat-usage"
          checked={current.usage}
          onCheckedChange={(checked) => onSave({ ...current, usage: checked })}
        />
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.syncCategories.usageHint")}
      </p>
      {partial && (
        <p className="text-xs text-amber-600 dark:text-amber-400">
          {t("settings.syncCategories.partialHint")}
        </p>
      )}
    </div>
  );
}
