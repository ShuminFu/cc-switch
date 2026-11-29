import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { KeyRound } from "lucide-react";
import { toast } from "sonner";
import { ToggleRow } from "@/components/ui/toggle-row";
import { settingsApi } from "@/lib/api";
import type { ProviderKeyMigration } from "@/lib/api/commands";
import { queryKeys } from "@/lib/query/keys";
import { backendErrorText } from "@/utils/errorUtils";

/**
 * "Store provider API keys in the OS keychain" (CCS-304). Turning it on or
 * off migrates the stored keys; the migration report is shown, including
 * references that could not be resolved. Disabled when this device has no
 * usable keychain.
 */
export function ProviderKeyStorageToggle() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [isSaving, setIsSaving] = useState(false);
  const [report, setReport] = useState<
    (ProviderKeyMigration & { enabled: boolean }) | null
  >(null);
  const { data: status } = useQuery({
    queryKey: queryKeys.providerKeyStorage,
    queryFn: () => settingsApi.getProviderKeyStorage(),
  });

  if (!status) return null;
  const unavailable = !status.keychainAvailable;

  const handleChange = async (enabled: boolean) => {
    setIsSaving(true);
    try {
      const migration = await settingsApi.setProviderKeyStorage(enabled);
      setReport({ ...migration, enabled });
      toast.success(
        t(
          enabled
            ? "settings.providerKeyStorage.movedIn"
            : "settings.providerKeyStorage.movedOut",
          { count: migration.keys },
        ),
      );
    } catch (error) {
      toast.error(
        t("settings.providerKeyStorage.failed", {
          error: backendErrorText(error, t),
        }),
      );
    } finally {
      setIsSaving(false);
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providerKeyStorage,
      });
      // Provider settings now hold keychain references (or plain keys again).
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.all,
      });
    }
  };

  return (
    <div className="space-y-2" data-testid="provider-key-storage">
      <ToggleRow
        icon={<KeyRound className="h-4 w-4 text-primary" />}
        title={t("settings.providerKeyStorage.title")}
        description={t("settings.providerKeyStorage.description")}
        checked={status.enabled}
        onCheckedChange={(checked) => void handleChange(checked)}
        disabled={isSaving || (unavailable && !status.enabled)}
      />
      {unavailable && (
        <p className="text-xs text-amber-700 dark:text-amber-300" role="note">
          {t("settings.providerKeyStorage.unavailable")}
        </p>
      )}
      <ul className="list-disc space-y-0.5 pl-5 text-xs text-muted-foreground">
        <li>{t("settings.providerKeyStorage.tomlNote")}</li>
        <li>{t("settings.providerKeyStorage.exportNote")}</li>
        {status.keysInKeychain > 0 && (
          <li>
            {t("settings.providerKeyStorage.keysInKeychain", {
              count: status.keysInKeychain,
            })}
          </li>
        )}
      </ul>
      {report && (
        <div
          role="status"
          data-testid="provider-key-migration"
          className="rounded-md border border-border bg-muted/40 px-3 py-2 text-xs"
        >
          <p>
            {t(
              report.enabled
                ? "settings.providerKeyStorage.reportIn"
                : "settings.providerKeyStorage.reportOut",
              { keys: report.keys, providers: report.providers },
            )}
          </p>
          {report.unresolved > 0 && (
            <p className="mt-1 text-amber-700 dark:text-amber-300">
              {t("settings.providerKeyStorage.unresolved", {
                count: report.unresolved,
              })}
            </p>
          )}
        </div>
      )}
    </div>
  );
}
