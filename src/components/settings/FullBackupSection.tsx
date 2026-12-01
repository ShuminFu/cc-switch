/**
 * Complete backups (CCS-1318): an encrypted full export (database with the
 * keychain-held provider keys resolved, settings, switch history, packs),
 * restoring one (or a remote backup) and entering again the provider keys
 * the keychain cannot resolve.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Archive, KeyRound, RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { fullBackupApi, type UnresolvedKeyRef } from "@/lib/api/fullBackup";
import { invalidateAfterDataReplace } from "@/lib/query/invalidation";
import { queryKeys } from "@/lib/query/keys";
import { unresolvedKeyRefsOptions } from "@/lib/query/fullBackupQueries";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Shortest passphrase the backend accepts. */
const MIN_PASSPHRASE = 8;

function KeyReentry({ entry }: { entry: UnresolvedKeyRef }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [key, setKey] = useState("");
  const save = useAppMutation({
    mutationFn: () =>
      fullBackupApi.reenterKey(
        entry.app,
        entry.providerId,
        entry.refId,
        key.trim(),
      ),
    onSuccess: async () => {
      setKey("");
      toast.success(t("fullBackup.keySaved", { provider: entry.providerName }));
      await queryClient.invalidateQueries({
        queryKey: queryKeys.unresolvedKeyRefs,
      });
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.all,
      });
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const label = t("fullBackup.keyFor", {
    provider: entry.providerName,
    app: entry.app,
    field: entry.field,
  });
  return (
    <form
      className="flex flex-wrap items-center gap-2 text-xs"
      data-testid="unresolved-key"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <span className="min-w-40 flex-1">{label}</span>
      <Input
        type="password"
        className="h-7 w-56 text-xs"
        value={key}
        onChange={(e) => setKey(e.target.value)}
        aria-label={label}
        autoComplete="off"
      />
      <Button
        type="submit"
        size="sm"
        variant="outline"
        className="h-7 text-xs"
        disabled={!key.trim() || save.isPending}
      >
        {t("fullBackup.saveKey")}
      </Button>
    </form>
  );
}

export function FullBackupSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [exportPassphrase, setExportPassphrase] = useState("");
  const [restorePassphrase, setRestorePassphrase] = useState("");
  const { data: unresolved = [] } = useQuery(unresolvedKeyRefsOptions());

  const exportAll = useAppMutation({
    mutationFn: () => fullBackupApi.export(exportPassphrase),
    onSuccess: (summary) => {
      if (!summary) return;
      setExportPassphrase("");
      if (summary.unresolvedKeyRefs.length > 0) {
        toast.warning(
          t("fullBackup.exportedWithMissingKeys", {
            n: summary.unresolvedKeyRefs.length,
          }),
        );
      } else {
        toast.success(
          t("fullBackup.exported", {
            providers: summary.providers,
            history: summary.historyEntries,
            packs: summary.packs,
          }),
        );
      }
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const restore = useAppMutation({
    mutationFn: () => fullBackupApi.restore(restorePassphrase || undefined),
    onSuccess: async (report) => {
      if (!report) return;
      setRestorePassphrase("");
      await invalidateAfterDataReplace(queryClient);
      toast.success(
        t("fullBackup.restored", {
          history: report.historyEntries,
          packs: report.packsRestored,
          missing: report.unresolvedKeyRefs.length,
        }),
      );
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <div
      className="space-y-3 rounded-md border border-border p-3"
      data-testid="full-backup-section"
    >
      <div className="space-y-1">
        <Label className="flex items-center gap-1.5">
          <Archive className="h-3.5 w-3.5" aria-hidden="true" />
          {t("fullBackup.title")}
        </Label>
        <p className="text-xs text-muted-foreground">{t("fullBackup.hint")}</p>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Input
          type="password"
          className="h-7 w-56 text-xs"
          value={exportPassphrase}
          onChange={(e) => setExportPassphrase(e.target.value)}
          placeholder={t("fullBackup.passphrase")}
          aria-label={t("fullBackup.passphrase")}
          autoComplete="new-password"
        />
        <Button
          size="sm"
          variant="outline"
          className="h-7 px-2 text-xs"
          disabled={
            exportPassphrase.length < MIN_PASSPHRASE || exportAll.isPending
          }
          onClick={() => exportAll.mutate()}
        >
          <Archive className="mr-1 h-3 w-3" />
          {t("fullBackup.export")}
        </Button>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Input
          type="password"
          className="h-7 w-56 text-xs"
          value={restorePassphrase}
          onChange={(e) => setRestorePassphrase(e.target.value)}
          placeholder={t("fullBackup.restorePassphrase")}
          aria-label={t("fullBackup.restorePassphrase")}
          autoComplete="off"
        />
        <Button
          size="sm"
          variant="outline"
          className="h-7 px-2 text-xs"
          disabled={restore.isPending}
          onClick={() => restore.mutate()}
        >
          <RotateCcw className="mr-1 h-3 w-3" />
          {t("fullBackup.restore")}
        </Button>
      </div>

      {unresolved.length > 0 && (
        <div className="space-y-2" role="alert">
          <p className="flex items-center gap-1.5 text-xs font-medium text-amber-700 dark:text-amber-300">
            <KeyRound className="h-3.5 w-3.5" aria-hidden="true" />
            {t("fullBackup.missingKeys", { n: unresolved.length })}
          </p>
          {unresolved.map((entry) => (
            <KeyReentry key={entry.refId} entry={entry} />
          ))}
        </div>
      )}
    </div>
  );
}
