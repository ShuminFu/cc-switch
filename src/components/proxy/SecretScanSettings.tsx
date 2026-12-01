import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Save } from "lucide-react";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import type { AppId } from "@/lib/api";
import { proxyToolsApi, type SecretScanMode } from "@/lib/api/proxyTools";
import { extractErrorMessage } from "@/utils/errorUtils";

const MODES: SecretScanMode[] = ["off", "warn", "redact", "block"];

/** RT-08: per-app secret scanning of outbound prompts. */
export function SecretScanSettings({ appType }: { appType: AppId }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const key = ["proxyTools", "secretScan", appType] as const;
  const { data } = useQuery({
    queryKey: key,
    queryFn: () => proxyToolsApi.getSecretScanSettings(appType),
  });
  const [mode, setMode] = useState<SecretScanMode>("off");
  useEffect(() => {
    if (data) setMode(data.mode);
  }, [data]);
  const save = useMutation({
    mutationFn: (next: SecretScanMode) =>
      proxyToolsApi.saveSecretScanSettings(appType, { mode: next }),
    onSuccess: (saved) => {
      queryClient.setQueryData(key, saved);
      toast.success(t("proxyTools.saved"));
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <section
      className="space-y-3 rounded-lg border border-border/50 p-4"
      data-setting-id="secretScan"
    >
      <div>
        <h4 className="text-sm font-semibold">
          {t("proxyTools.secretScan.title")}
        </h4>
        <p className="text-xs text-muted-foreground">
          {t("proxyTools.secretScan.description")}
        </p>
      </div>
      <div className="flex flex-wrap items-center gap-4">
        <label className="flex items-center gap-2 text-sm">
          {t("proxyTools.secretScan.mode")}
          <select
            className="h-9 rounded-md border border-input bg-background px-2 text-sm"
            value={mode}
            onChange={(e) => setMode(e.target.value as SecretScanMode)}
          >
            {MODES.map((m) => (
              <option key={m} value={m}>
                {t(`proxyTools.secretScan.modes.${m}`)}
              </option>
            ))}
          </select>
        </label>
        <Button size="sm" onClick={() => save.mutate(mode)}>
          <Save className="mr-1 h-4 w-4" />
          {t("common.save")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t(`proxyTools.secretScan.hints.${mode}`)}
      </p>
    </section>
  );
}
