import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { KeyRound, Loader2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  settingsApi,
  type SecretMigrationReport,
  type SecretStorageStatus,
} from "@/lib/api/settings";
import { notifyError } from "@/lib/errors/notify";

const STATUS_KEY = ["secretStorageStatus"] as const;

/**
 * 供应商 API Key 存入系统钥匙串（FEAT-12）：开启时把数据库中的密钥迁移到
 * macOS 钥匙串 / Windows 凭据管理器 / Secret Service（都不可用时改用配置目录中的
 * 加密文件，超过 1 KiB 的值也总是放在那里），关闭时移回数据库。
 */
export function KeychainSecretsField() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [scrubbing, setScrubbing] = useState(false);
  const { data: status } = useQuery<SecretStorageStatus>({
    queryKey: STATUS_KEY,
    queryFn: () => settingsApi.getSecretStorageStatus(),
  });

  const report = (r: SecretMigrationReport, successKey: string) => {
    if (r.failures.length > 0) {
      toast.warning(
        t("settings.keychainSecrets.partial", {
          count: r.failures.length,
          names: r.failures.map((f) => f.providerName).join(", "),
        }),
        { description: r.failures[0]?.error },
      );
    } else {
      toast.success(t(successKey, { count: r.secrets }), {
        closeButton: true,
      });
    }
  };

  const handleToggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      if (enabled) {
        report(
          await settingsApi.migrateSecretsToKeychain(),
          "settings.keychainSecrets.migrated",
        );
      } else {
        report(
          await settingsApi.restoreSecretsFromKeychain(),
          "settings.keychainSecrets.restored",
        );
      }
    } catch (error) {
      notifyError(
        enabled
          ? t("settings.keychainSecrets.migrateFailed")
          : t("settings.keychainSecrets.restoreFailed"),
        error,
      );
    } finally {
      setBusy(false);
      await queryClient.invalidateQueries({ queryKey: STATUS_KEY });
    }
  };

  const handleScrub = async () => {
    setScrubbing(true);
    try {
      const r = await settingsApi.scrubBackupSecrets();
      if (r.failures.length > 0) {
        toast.warning(
          t("settings.keychainSecrets.scrubPartial", {
            count: r.failures.length,
            names: r.failures.map((f) => f.file).join(", "),
          }),
          { description: r.failures[0]?.error },
        );
      } else {
        toast.success(
          t("settings.keychainSecrets.scrubbed", {
            count: r.secrets,
            files: r.filesScrubbed,
          }),
          { closeButton: true },
        );
      }
    } catch (error) {
      notifyError(t("settings.keychainSecrets.scrubFailed"), error);
    } finally {
      setScrubbing(false);
    }
  };

  return (
    <div className="mt-6 space-y-2 border-t border-border/50 pt-4">
      <div className="flex items-center justify-between gap-4">
        <Label htmlFor="secretsInKeychain" className="flex items-center gap-2">
          <KeyRound className="h-4 w-4" />
          {t("settings.keychainSecrets.label")}
        </Label>
        <div className="flex items-center gap-2">
          {busy ? <Loader2 className="h-4 w-4 animate-spin" /> : null}
          <Switch
            id="secretsInKeychain"
            checked={status?.enabled ?? false}
            disabled={busy || !status}
            onCheckedChange={(v) => void handleToggle(v)}
          />
        </div>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.keychainSecrets.hint")}
      </p>
      {status ? (
        <p className="text-xs text-muted-foreground">
          {t("settings.keychainSecrets.status", {
            keychain: status.keychainSecrets,
            database: status.databaseSecrets,
          })}
        </p>
      ) : null}
      {status?.enabled && status.backend ? (
        <p
          className="text-xs text-muted-foreground"
          data-testid="secret-storage-backend"
        >
          {status.backend === "encryptedFile"
            ? t("settings.keychainSecrets.backendFile")
            : t("settings.keychainSecrets.backendKeychain")}
        </p>
      ) : null}
      {status && status.fileSecrets > 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("settings.keychainSecrets.fileEntries", {
            count: status.fileSecrets,
          })}
          {status.filePath ? (
            <span className="block break-all font-mono">
              {status.filePath}
            </span>
          ) : null}
        </p>
      ) : null}
      {status?.fileError ? (
        <p className="break-all text-xs text-destructive">
          {t("settings.keychainSecrets.fileError", {
            error: status.fileError,
          })}
        </p>
      ) : null}
      {status?.enabled ? (
        <div className="flex items-center justify-between gap-4 pt-1">
          <p className="text-xs text-muted-foreground">
            {t("settings.keychainSecrets.scrubHint")}
          </p>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={busy || scrubbing}
            onClick={() => void handleScrub()}
          >
            {scrubbing ? (
              <Loader2 className="mr-1 h-3 w-3 animate-spin" />
            ) : null}
            {t("settings.keychainSecrets.scrub")}
          </Button>
        </div>
      ) : null}
    </div>
  );
}
