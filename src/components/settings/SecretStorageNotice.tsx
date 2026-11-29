import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { KeyRound, ShieldAlert } from "lucide-react";
import { settingsApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";

/**
 * Shows where sync passwords / OAuth tokens are stored (CCS-304): the OS
 * keychain, or the file fallback when no keychain is available.
 */
export function SecretStorageNotice() {
  const { t } = useTranslation();
  const { data: backend } = useQuery({
    queryKey: queryKeys.secretStorageBackend,
    queryFn: () => settingsApi.getSecretStorageBackend(),
    staleTime: Infinity,
  });

  if (!backend) return null;

  if (backend === "keychain") {
    return (
      <p
        className="flex items-center gap-1.5 text-xs text-muted-foreground"
        data-testid="secret-storage-backend"
      >
        <KeyRound className="h-3.5 w-3.5" aria-hidden="true" />
        {t("settings.secretStorage.keychain")}
      </p>
    );
  }

  return (
    <div
      role="status"
      data-testid="secret-storage-backend"
      className="flex gap-2 rounded-lg border border-amber-300/70 bg-amber-50/80 px-3 py-2 text-xs text-amber-900 dark:border-amber-500/50 dark:bg-amber-950/30 dark:text-amber-200"
    >
      <ShieldAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      <div>
        <p className="font-medium">{t("settings.secretStorage.file")}</p>
        <p className="mt-0.5 text-[11px] text-amber-700/90 dark:text-amber-300/80">
          {t("settings.secretStorage.fileHint")}
        </p>
      </div>
    </div>
  );
}
