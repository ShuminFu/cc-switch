import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { Button } from "@/components/ui/button";
import { useSaveSettingsMutation } from "@/lib/query/mutations";
import { useSettingsQuery } from "@/lib/query/queries";
import type { UpdateChannel } from "@/lib/updater";
import { extractErrorMessage } from "@/utils/errorUtils";

/** FEAT-17: choose between the stable and beta update channels. */
export function UpdateChannelSettings({
  onChanged,
}: {
  onChanged?: () => void;
}) {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const save = useSaveSettingsMutation();
  const current: UpdateChannel =
    settings?.updateChannel === "beta" ? "beta" : "stable";

  const select = async (channel: UpdateChannel) => {
    if (!settings || channel === current) return;
    try {
      await save.mutateAsync({ ...settings, updateChannel: channel });
      onChanged?.();
    } catch (error) {
      toast.error(t("common.operationFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    }
  };

  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      <span className="text-muted-foreground">
        {t("settings.updateChannel.label")}
      </span>
      <div
        role="radiogroup"
        aria-label={t("settings.updateChannel.label")}
        className="inline-flex gap-1 rounded-md border border-border-default bg-background p-0.5"
      >
        {(["stable", "beta"] as const).map((channel) => (
          <Button
            key={channel}
            type="button"
            role="radio"
            aria-checked={current === channel}
            size="sm"
            variant={current === channel ? "default" : "ghost"}
            className="h-6 px-2 text-xs"
            disabled={!settings || save.isPending}
            onClick={() => void select(channel)}
          >
            {t(`settings.updateChannel.${channel}`)}
          </Button>
        ))}
      </div>
      {current === "beta" && (
        <span className="text-amber-600 dark:text-amber-400">
          {t("settings.updateChannel.betaHint")}
        </span>
      )}
    </div>
  );
}
