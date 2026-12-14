import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { settingsApi } from "@/lib/api";
import { settingsKeys } from "@/lib/query/keys";

/**
 * Persistent notice for a settings.json load failure. The startup toast can be
 * dismissed; this banner stays on the Settings page until the user resets.
 */
export function SettingsLoadFailureBanner() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const { data: failure } = useQuery({
    queryKey: settingsKeys.loadFailure,
    queryFn: () => settingsApi.getSettingsLoadFailure(),
  });

  const reset = useMutation({
    mutationFn: () => settingsApi.resetSettingsAfterLoadFailure(),
    onSuccess: async () => {
      toast.success(t("migration.settingsResetSuccess"));
      await queryClient.invalidateQueries({ queryKey: settingsKeys.all });
    },
    onError: (error: unknown) => {
      toast.error(t("migration.settingsResetFailed"), {
        description: String(error),
      });
    },
  });

  if (!failure) return null;

  return (
    <Alert
      variant="destructive"
      className="mb-4"
      data-testid="settings-load-failure-banner"
    >
      <AlertTriangle className="h-4 w-4" />
      <AlertTitle>{t("migration.settingsLoadFailedTitle")}</AlertTitle>
      <AlertDescription className="space-y-3">
        <p className="break-all select-text">
          {failure.backupPath
            ? t("migration.settingsLoadFailedDescription", {
                backup: failure.backupPath,
              })
            : t("migration.settingsLoadFailedNoBackup", {
                path: failure.path,
              })}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            variant="destructive"
            disabled={reset.isPending}
            onClick={() => reset.mutate()}
          >
            <RotateCcw className="mr-1 h-4 w-4" />
            {t("migration.settingsLoadFailedReset")}
          </Button>
        </div>
      </AlertDescription>
    </Alert>
  );
}
