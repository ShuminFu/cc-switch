import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Lock, LockOpen } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { settingsApi } from "@/lib/api/settings";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";

const KEY = queryKeys.syncEncryptionEnabled;
const MIN_LENGTH = 8;

/**
 * FEAT-02: end-to-end encryption for WebDAV / S3 sync. The passphrase never
 * leaves this device and is required on every device that syncs.
 */
export function SyncEncryptionCard() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: enabled } = useQuery({
    queryKey: KEY,
    queryFn: () => settingsApi.getSyncEncryptionEnabled(),
  });
  const [passphrase, setPassphrase] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);

  const tooShort = passphrase.length > 0 && passphrase.length < MIN_LENGTH;
  const mismatch = confirm.length > 0 && confirm !== passphrase;
  const canSave = passphrase.length >= MIN_LENGTH && confirm === passphrase;

  const save = async (value: string | null) => {
    setBusy(true);
    try {
      await settingsApi.setSyncEncryptionPassphrase(value);
      await queryClient.invalidateQueries({ queryKey: KEY });
      setPassphrase("");
      setConfirm("");
      toast.success(
        value
          ? t("settings.syncEncryption.enabledToast")
          : t("settings.syncEncryption.disabledToast"),
      );
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3 rounded-lg border p-4">
      <div className="flex items-center gap-2">
        {enabled ? (
          <Lock className="h-4 w-4 text-green-600" />
        ) : (
          <LockOpen className="h-4 w-4 text-muted-foreground" />
        )}
        <h4 className="text-sm font-semibold">
          {t("settings.syncEncryption.title")}
        </h4>
        <span className="text-xs text-muted-foreground">
          {enabled
            ? t("settings.syncEncryption.statusOn")
            : t("settings.syncEncryption.statusOff")}
        </span>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.syncEncryption.description")}
      </p>
      <div className="grid gap-2 md:grid-cols-2">
        <div className="space-y-1">
          <Label htmlFor="sync-passphrase">
            {enabled
              ? t("settings.syncEncryption.newPassphrase")
              : t("settings.syncEncryption.passphrase")}
          </Label>
          <Input
            id="sync-passphrase"
            type="password"
            autoComplete="new-password"
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
          />
          {tooShort && (
            <p className="text-xs text-red-500">
              {t("settings.syncEncryption.tooShort", { min: MIN_LENGTH })}
            </p>
          )}
        </div>
        <div className="space-y-1">
          <Label htmlFor="sync-passphrase-confirm">
            {t("settings.syncEncryption.confirm")}
          </Label>
          <Input
            id="sync-passphrase-confirm"
            type="password"
            autoComplete="new-password"
            value={confirm}
            onChange={(e) => setConfirm(e.target.value)}
          />
          {mismatch && (
            <p className="text-xs text-red-500">
              {t("settings.syncEncryption.mismatch")}
            </p>
          )}
        </div>
      </div>
      <div className="flex justify-end gap-2">
        {enabled && (
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={busy}
            onClick={() => void save(null)}
          >
            {t("settings.syncEncryption.disable")}
          </Button>
        )}
        <Button
          type="button"
          size="sm"
          disabled={busy || !canSave}
          onClick={() => void save(passphrase)}
        >
          {enabled
            ? t("settings.syncEncryption.change")
            : t("settings.syncEncryption.enable")}
        </Button>
      </div>
    </div>
  );
}
