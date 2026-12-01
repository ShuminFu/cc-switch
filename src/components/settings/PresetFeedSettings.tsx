import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { PackageCheck, RefreshCw } from "lucide-react";
import type { SettingsFormState } from "@/hooks/useSettings";
import { ToggleRow } from "@/components/ui/toggle-row";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { presetFeedApi } from "@/lib/api/presetFeed";
import { presetFeedQueryKey, usePresetFeedStatus } from "@/hooks/usePresetFeed";

interface PresetFeedSettingsProps {
  settings: SettingsFormState;
  onChange: (updates: Partial<SettingsFormState>) => Promise<boolean> | void;
}

/** "Preset updates: Automatic / Off", feed URL, last updated, check now (FEAT-05). */
export function PresetFeedSettings({
  settings,
  onChange,
}: PresetFeedSettingsProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: status } = usePresetFeedStatus();
  const enabled = settings.presetFeedEnabled ?? true;
  const [url, setUrl] = useState(settings.presetFeedUrl ?? "");

  useEffect(() => {
    setUrl(settings.presetFeedUrl ?? "");
  }, [settings.presetFeedUrl]);

  const save = async (updates: Partial<SettingsFormState>) => {
    await onChange(updates);
    await queryClient.invalidateQueries({ queryKey: presetFeedQueryKey });
  };

  const checkNow = useMutation({
    mutationFn: presetFeedApi.checkNow,
    onSuccess: (next) => {
      queryClient.setQueryData(presetFeedQueryKey, next);
      if (next.lastError) {
        toast.error(t("settings.presetFeed.checkFailed"), {
          description: next.lastError,
        });
      } else {
        toast.success(t("settings.presetFeed.checkSucceeded"));
      }
    },
    onError: (error) => {
      toast.error(t("settings.presetFeed.checkFailed"), {
        description: error instanceof Error ? error.message : String(error),
      });
    },
  });

  const lastUpdated =
    status?.lastUpdatedAt != null
      ? new Date(status.lastUpdatedAt).toLocaleString()
      : t("settings.presetFeed.bundledOnly");

  return (
    <section className="space-y-4">
      <div className="flex items-center gap-2 pb-2 border-b border-border/40">
        <PackageCheck className="h-4 w-4 text-primary" />
        <h3 className="text-sm font-medium">
          {t("settings.presetFeed.title")}
        </h3>
      </div>

      <div className="space-y-3">
        <ToggleRow
          icon={<PackageCheck className="h-4 w-4 text-emerald-500" />}
          title={t("settings.presetFeed.automatic")}
          description={t("settings.presetFeed.description")}
          checked={enabled}
          onCheckedChange={(value) => void save({ presetFeedEnabled: value })}
        />

        <div className="space-y-2 rounded-xl border border-border bg-card/50 p-4">
          <label
            htmlFor="preset-feed-url"
            className="text-xs font-medium text-muted-foreground"
          >
            {t("settings.presetFeed.url")}
          </label>
          <Input
            id="preset-feed-url"
            value={url}
            placeholder={status?.defaultUrl}
            disabled={!enabled}
            onChange={(e) => setUrl(e.target.value)}
            onBlur={() => {
              const next = url.trim();
              if (next !== (settings.presetFeedUrl ?? "")) {
                void save({ presetFeedUrl: next || undefined });
              }
            }}
            className="h-8 text-xs"
          />
          <div className="flex items-center justify-between gap-4 pt-1">
            <p className="text-xs text-muted-foreground">
              {t("settings.presetFeed.lastUpdated", { time: lastUpdated })}
              {status?.version != null &&
                ` · ${t("settings.presetFeed.version", { version: status.version })}`}
            </p>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 gap-1.5 text-xs"
              disabled={!enabled || checkNow.isPending}
              onClick={() => checkNow.mutate()}
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${checkNow.isPending ? "animate-spin" : ""}`}
              />
              {t("settings.presetFeed.checkNow")}
            </Button>
          </div>
        </div>
      </div>
    </section>
  );
}
