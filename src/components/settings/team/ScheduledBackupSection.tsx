import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderOpen, ShieldCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { ConfirmDialog } from "@/components/ConfirmDialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { settingsApi } from "@/lib/api";
import { teamSyncApi } from "@/lib/api/teamSync";
import { extractErrorMessage } from "@/utils/errorUtils";

const KEY = ["scheduledBackup"] as const;
const LIST_KEY = ["scheduledBackups"] as const;

/**
 * TS-06: encrypted backups on a schedule to a folder of the user's choice
 * (iCloud/Dropbox/NAS), with retention and restore.
 */
export function ScheduledBackupSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: KEY,
    queryFn: teamSyncApi.getScheduledBackup,
  });
  const { data: backups } = useQuery({
    queryKey: LIST_KEY,
    queryFn: teamSyncApi.listScheduledBackups,
  });
  const [folder, setFolder] = useState("");
  const [interval, setIntervalHours] = useState(24);
  const [retain, setRetain] = useState(7);
  const [passphrase, setPassphrase] = useState("");
  const [busy, setBusy] = useState(false);
  const [restoreName, setRestoreName] = useState<string | null>(null);

  useEffect(() => {
    if (!data) return;
    setFolder(data.folder);
    setIntervalHours(data.intervalHours);
    setRetain(data.retain);
  }, [data]);

  const save = async (enabled: boolean, nextFolder = folder) => {
    try {
      const next = await teamSyncApi.setScheduledBackup({
        enabled,
        folder: nextFolder,
        intervalHours: interval,
        retain,
        passphrase: passphrase || undefined,
      });
      setPassphrase("");
      queryClient.setQueryData(KEY, next);
      return true;
    } catch (error) {
      toast.error(extractErrorMessage(error));
      return false;
    }
  };

  const browse = async () => {
    const picked = await settingsApi.selectConfigDirectory(folder || undefined);
    if (picked) setFolder(picked);
  };

  const backupNow = async () => {
    setBusy(true);
    try {
      if (!(await save(data?.enabled ?? false))) return;
      const entry = await teamSyncApi.runScheduledBackup();
      toast.success(t("teamSync.backup.done", { file: entry.fileName }));
      await queryClient.invalidateQueries({ queryKey: LIST_KEY });
      await queryClient.invalidateQueries({ queryKey: KEY });
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const restore = async (fileName: string) => {
    setRestoreName(null);
    setBusy(true);
    try {
      await teamSyncApi.restoreScheduledBackup(fileName);
      toast.success(t("teamSync.backup.restored"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  if (!data) return null;
  const passphraseShort = passphrase.length > 0 && passphrase.length < 8;

  return (
    <section className="mt-6 space-y-3 rounded-lg border border-border/60 p-4">
      <header className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <ShieldCheck className="size-4 text-emerald-500" />
          <h4 className="text-sm font-medium">{t("teamSync.backup.title")}</h4>
        </div>
        <Switch
          aria-label={t("teamSync.backup.title")}
          checked={data.enabled}
          disabled={!folder.trim() || (!data.passphraseSet && !passphrase)}
          onCheckedChange={(on) => void save(on)}
        />
      </header>
      <p className="text-xs text-muted-foreground">
        {t("teamSync.backup.description")}
      </p>
      <div className="flex gap-2">
        <Input
          aria-label={t("teamSync.backup.folder")}
          placeholder={t("teamSync.backup.folder")}
          value={folder}
          onChange={(e) => setFolder(e.target.value)}
        />
        <Button
          variant="outline"
          size="icon"
          aria-label={t("teamSync.git.browse")}
          onClick={() => void browse()}
        >
          <FolderOpen className="size-4" />
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <label htmlFor="scheduled-backup-interval">
          {t("teamSync.backup.interval")}
        </label>
        <Input
          id="scheduled-backup-interval"
          type="number"
          min={1}
          className="h-8 w-20 text-xs"
          value={interval}
          onChange={(e) =>
            setIntervalHours(Math.max(1, Number(e.target.value) || 1))
          }
        />
        <label htmlFor="scheduled-backup-retain">
          {t("teamSync.backup.retain")}
        </label>
        <Input
          id="scheduled-backup-retain"
          type="number"
          min={1}
          className="h-8 w-20 text-xs"
          value={retain}
          onChange={(e) => setRetain(Math.max(1, Number(e.target.value) || 1))}
        />
      </div>
      <Input
        type="password"
        autoComplete="new-password"
        aria-label={t("teamSync.backup.passphrase")}
        placeholder={
          data.passphraseSet
            ? t("teamSync.backup.passphraseSet")
            : t("teamSync.backup.passphrase")
        }
        value={passphrase}
        onChange={(e) => setPassphrase(e.target.value)}
      />
      {passphraseShort && (
        <p className="text-xs text-destructive">
          {t("settings.syncEncryption.tooShort")}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="outline"
          disabled={busy || passphraseShort}
          onClick={() => void save(data.enabled)}
        >
          {t("common.save")}
        </Button>
        <Button
          size="sm"
          disabled={
            busy ||
            passphraseShort ||
            !folder.trim() ||
            (!data.passphraseSet && !passphrase)
          }
          onClick={() => void backupNow()}
        >
          {t("teamSync.backup.now")}
        </Button>
      </div>
      {data.lastBackupAt != null && (
        <p className="text-xs text-muted-foreground">
          {t("teamSync.backup.last", {
            time: new Date(data.lastBackupAt).toLocaleString(),
          })}
        </p>
      )}
      {data.lastError && (
        <p className="text-xs text-destructive">{data.lastError}</p>
      )}
      {(backups ?? []).length > 0 && (
        <ul className="space-y-1" aria-label={t("teamSync.backup.list")}>
          {(backups ?? []).map((b) => (
            <li
              key={b.fileName}
              className="flex items-center justify-between gap-2 rounded border border-border/50 px-2 py-1 text-xs"
            >
              <span className="truncate font-mono">{b.fileName}</span>
              <span className="text-muted-foreground">
                {(b.sizeBytes / 1024).toFixed(0)} KB
              </span>
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() => setRestoreName(b.fileName)}
              >
                {t("teamSync.backup.restore")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <ConfirmDialog
        isOpen={restoreName !== null}
        title={t("teamSync.backup.restoreTitle")}
        message={t("teamSync.backup.restoreMessage", {
          file: restoreName ?? "",
        })}
        confirmText={t("teamSync.backup.restore")}
        onConfirm={() => restoreName && void restore(restoreName)}
        onCancel={() => setRestoreName(null)}
      />
    </section>
  );
}
