import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Plus, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { settingsApi } from "@/lib/api/settings";
import { useSettingsQuery } from "@/lib/query";
import type { ProfileDirectoryRule } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";

interface Props {
  profiles: { id: string; name: string }[];
}

/**
 * FEAT-10: directory → project rules (paths or globs). When a session is resumed from the
 * Session Manager, or a provider terminal is opened, inside a matching directory, that
 * project is applied first.
 */
export function ProfileDirectoryRules({ profiles }: Props) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const [rules, setRules] = useState<ProfileDirectoryRule[]>([]);
  const [dirty, setDirty] = useState(false);

  useEffect(() => {
    if (!dirty) setRules(settings?.profileDirectoryRules ?? []);
  }, [settings, dirty]);

  const update = (next: ProfileDirectoryRule[]) => {
    setRules(next);
    setDirty(true);
  };

  const save = async () => {
    const cleaned = rules
      .map((r) => ({ path: r.path.trim(), profileId: r.profileId }))
      .filter((r) => r.path && r.profileId);
    try {
      await settingsApi.patch({ profileDirectoryRules: cleaned });
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
      setDirty(false);
      toast.success(t("profiles.directoryRules.saved"));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  return (
    <div className="space-y-2 border-t px-6 pb-4 pt-3">
      <div>
        <p className="text-sm font-medium">
          {t("profiles.directoryRules.title")}
        </p>
        <p className="text-xs text-muted-foreground">
          {t("profiles.directoryRules.description")}
        </p>
        <p className="text-xs text-muted-foreground">
          {t("profiles.directoryRules.globHint")}
        </p>
        <p className="font-mono text-xs text-muted-foreground">
          {t("profiles.directoryRules.cliHint")}
        </p>
      </div>
      {rules.map((rule, index) => (
        <div key={index} className="flex items-center gap-1.5">
          <Input
            aria-label={t("a11y.projectDirectory")}
            className="h-8 flex-1 font-mono text-xs"
            placeholder={`${t("profiles.directoryRules.pathPlaceholder")}, ${t("profiles.directoryRules.globPlaceholder")}`}
            value={rule.path}
            onChange={(e) =>
              update(
                rules.map((r, i) =>
                  i === index ? { ...r, path: e.target.value } : r,
                ),
              )
            }
          />
          <select
            aria-label={t("profiles.directoryRules.profile")}
            className="h-8 rounded-md border bg-background px-2 text-xs"
            value={rule.profileId}
            onChange={(e) =>
              update(
                rules.map((r, i) =>
                  i === index ? { ...r, profileId: e.target.value } : r,
                ),
              )
            }
          >
            <option value="">{t("profiles.directoryRules.profile")}</option>
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="h-8 w-8"
            aria-label={t("a11y.delete")}
            onClick={() => update(rules.filter((_, i) => i !== index))}
          >
            <Trash2 className="h-3.5 w-3.5 text-destructive" />
          </Button>
        </div>
      ))}
      <div className="flex justify-between">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={profiles.length === 0}
          onClick={() => update([...rules, { path: "", profileId: "" }])}
        >
          <Plus className="mr-1 h-3.5 w-3.5" />
          {t("profiles.directoryRules.add")}
        </Button>
        <Button
          type="button"
          size="sm"
          disabled={!dirty}
          onClick={() => void save()}
        >
          {t("common.save")}
        </Button>
      </div>
    </div>
  );
}
