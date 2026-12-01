import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { backupsApi, type CodexMigrationBackup } from "@/lib/api/settings";
import { extractErrorMessage } from "@/utils/errorUtils";

const QUERY_KEY = ["codexMigrationBackups"] as const;

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/**
 * Codex 会话迁移备份（DB-02）：`~/.cc-switch/backups/<迁移名>/<时间>` 目录从不自动清理，
 * 这里列出大小并允许逐个删除。统一会话迁移的备份是还原账本，删除前额外提示。
 */
export function CodexMigrationBackupsSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [pending, setPending] = useState<CodexMigrationBackup | null>(null);
  const { data: backups = [] } = useQuery({
    queryKey: QUERY_KEY,
    queryFn: () => backupsApi.listCodexMigrationBackups(),
  });

  if (backups.length === 0) return null;

  const remove = async (backup: CodexMigrationBackup) => {
    try {
      await backupsApi.deleteCodexMigrationBackup(
        backup.migration,
        backup.name,
      );
      await queryClient.invalidateQueries({ queryKey: QUERY_KEY });
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setPending(null);
    }
  };

  return (
    <div className="space-y-2">
      <div>
        <h4 className="text-sm font-medium">
          {t("settings.codexMigrationBackups.title")}
        </h4>
        <p className="text-xs text-muted-foreground">
          {t("settings.codexMigrationBackups.description")}
        </p>
      </div>
      <div className="space-y-1">
        {backups.map((backup) => (
          <div
            key={`${backup.migration}/${backup.name}`}
            className="flex items-center justify-between gap-3 rounded-md border border-border-default px-3 py-2 text-sm"
          >
            <div className="min-w-0">
              <div className="truncate font-mono text-xs">{backup.name}</div>
              <div className="truncate text-xs text-muted-foreground">
                {backup.migration} ·{" "}
                {t("settings.codexMigrationBackups.files", {
                  count: backup.fileCount,
                })}{" "}
                · {formatBytes(backup.sizeBytes)}
              </div>
            </div>
            <Button
              size="icon"
              variant="ghost"
              aria-label={t("common.delete")}
              title={t("common.delete")}
              onClick={() => setPending(backup)}
            >
              <Trash2 className="h-4 w-4" />
            </Button>
          </div>
        ))}
      </div>
      {pending && (
        <ConfirmDialog
          isOpen
          title={t("settings.codexMigrationBackups.confirmTitle")}
          message={
            pending.restoreLedger
              ? t("settings.codexMigrationBackups.confirmLedger")
              : t("settings.codexMigrationBackups.confirm")
          }
          onConfirm={() => void remove(pending)}
          onCancel={() => setPending(null)}
        />
      )}
    </div>
  );
}
