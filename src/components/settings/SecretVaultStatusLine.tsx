import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, Database, KeyRound, ShieldCheck } from "lucide-react";
import { settingsApi, type SecretVaultStatus } from "@/lib/api/settings";
import { queryKeys } from "@/lib/query/keys";
import { cn } from "@/lib/utils";

/** UX-04: the vault status query, shared by the settings card and the health check. */
export function useSecretVaultStatus() {
  return useQuery({
    queryKey: queryKeys.secretVaultStatus,
    queryFn: () => settingsApi.getSecretVaultStatus(),
  });
}

/**
 * UX-04: "encrypted with the keychain / stored in the database / key
 * unavailable", plus a recovery hint when stored references cannot be
 * resolved on this machine.
 */
export function SecretVaultStatusLine({
  status,
  className,
}: {
  status: SecretVaultStatus;
  className?: string;
}) {
  const { t } = useTranslation();
  const { mode, unresolvedReferences } = status;
  const Icon =
    mode === "keychain"
      ? ShieldCheck
      : mode === "database"
        ? Database
        : AlertTriangle;
  return (
    <div className={cn("space-y-1", className)} data-testid="vault-mode">
      <p
        className={cn(
          "flex items-center gap-1.5 text-xs",
          mode === "keyUnavailable"
            ? "text-yellow-700 dark:text-yellow-400"
            : "text-muted-foreground",
        )}
        data-mode={mode}
      >
        <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
        {mode === "keychain"
          ? t("settings.providerSecrets.modeKeychain")
          : mode === "database"
            ? t("settings.providerSecrets.modeDatabase")
            : t("settings.providerSecrets.modeKeyUnavailable")}
      </p>
      {unresolvedReferences > 0 && (
        <div
          role="alert"
          className="flex items-start gap-1.5 rounded-md bg-red-50 p-2 text-xs text-red-800 dark:bg-red-900/20 dark:text-red-200"
        >
          <KeyRound
            className="mt-0.5 h-3.5 w-3.5 shrink-0"
            aria-hidden="true"
          />
          <span>
            {t("settings.providerSecrets.unresolved", {
              count: unresolvedReferences,
            })}{" "}
            {t("settings.providerSecrets.recovery")}
          </span>
        </div>
      )}
    </div>
  );
}
