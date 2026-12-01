import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { KeyRound } from "lucide-react";
import { toast } from "sonner";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { settingsApi } from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";
import {
  SecretVaultStatusLine,
  useSecretVaultStatus,
} from "./SecretVaultStatusLine";

const KEY = queryKeys.providerSecretsVault;

/**
 * FEAT-01: provider API keys live in a keychain-backed vault instead of the
 * database. Turning it off writes every key back into the database.
 */
export function ProviderSecretsCard() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const { data: status } = useQuery({
    queryKey: KEY,
    queryFn: () => settingsApi.getProviderSecretsVaultStatus(),
  });

  const vaultStatus = useSecretVaultStatus();

  const toggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      const count = await settingsApi.setProviderSecretsInKeychain(enabled);
      await queryClient.invalidateQueries({ queryKey: KEY });
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.all,
      });
      toast.success(
        t(
          enabled
            ? "settings.providerSecrets.enabledToast"
            : "settings.providerSecrets.disabledToast",
          { count },
        ),
      );
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const enabled = status?.enabled ?? true;
  const statusText = !enabled
    ? t("settings.providerSecrets.statusOff")
    : status?.active
      ? t("settings.providerSecrets.statusActive")
      : t("settings.providerSecrets.statusUnavailable");

  return (
    <div className="space-y-2 rounded-lg border border-border p-4">
      <div className="flex items-center justify-between gap-4">
        <div className="flex items-center gap-2">
          <KeyRound className="h-4 w-4 text-muted-foreground" />
          <Label htmlFor="provider-secrets-vault" className="font-semibold">
            {t("settings.providerSecrets.title")}
          </Label>
        </div>
        <Switch
          id="provider-secrets-vault"
          checked={enabled}
          disabled={busy || status === undefined}
          onCheckedChange={(v) => void toggle(v)}
        />
      </div>
      <p className="text-xs text-muted-foreground" data-testid="vault-status">
        {statusText}
      </p>
      {vaultStatus.data && <SecretVaultStatusLine status={vaultStatus.data} />}
      <p className="text-xs text-muted-foreground">
        {t("settings.providerSecrets.description")}
      </p>
    </div>
  );
}
