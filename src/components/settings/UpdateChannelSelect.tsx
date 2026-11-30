import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { settingsApi } from "@/lib/api/settings";
import { queryKeys } from "@/lib/query/keys";
import { useSettingsQuery } from "@/lib/query/queries";
import {
  UPDATE_CHANNELS,
  normalizeUpdateChannel,
  type UpdateChannel,
} from "@/lib/updater";
import { logError } from "@/lib/log";

interface UpdateChannelSelectProps {
  /** Runs after the channel was saved, e.g. to re-check for updates. */
  onChanged?: (channel: UpdateChannel) => void;
  disabled?: boolean;
}

/**
 * Stable / beta update channel (CCS-801). Saved as a key-level patch so a
 * stale settings snapshot elsewhere cannot revert it; the backend reads it
 * for every update check and download.
 */
export function UpdateChannelSelect({
  onChanged,
  disabled,
}: UpdateChannelSelectProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const [saving, setSaving] = useState(false);
  const channel = normalizeUpdateChannel(settings?.updateChannel);

  const handleChange = useCallback(
    async (value: string) => {
      const next = normalizeUpdateChannel(value);
      if (next === channel) return;
      setSaving(true);
      try {
        await settingsApi.patch({ updateChannel: next });
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
        onChanged?.(next);
      } catch (error) {
        logError("[UpdateChannelSelect] Failed to save channel", error);
        toast.error(t("settings.updateChannel.saveFailed"));
      } finally {
        setSaving(false);
      }
    },
    [channel, onChanged, queryClient, t],
  );

  return (
    <Select
      value={channel}
      onValueChange={(value) => void handleChange(value)}
      disabled={disabled || saving || !settings}
    >
      <SelectTrigger
        className="h-8 w-[8.5rem] text-xs"
        aria-label={t("settings.updateChannel.label")}
        title={t("settings.updateChannel.hint")}
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {UPDATE_CHANNELS.map((value) => (
          <SelectItem key={value} value={value} className="text-xs">
            {t(`settings.updateChannel.${value}`)}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
