import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { History, Loader2, Lock, RotateCcw } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { settingsApi, backupsApi } from "@/lib/api/settings";
import type {
  RemoteSnapshotEntry,
  SyncTransport,
} from "@/lib/api/bindings/sync_remote";
import { extractErrorMessage } from "@/utils/errorUtils";
import { ContentSummaryDiff } from "@/components/settings/ContentSummaryDiff";
import { formatDate } from "./format";
import { queryKeys } from "@/lib/query/keys";

interface RemoteSnapshotBrowserProps {
  /** The enabled sync backend; nothing is rendered when sync is off */
  transport: SyncTransport | null;
}

/**
 * "Restore from remote snapshot" (SYNC-F3): lists the current remote snapshot
 * and the earlier restore points kept next to it, and restores one into this
 * device after a safety backup. The remote itself is left unchanged.
 */
export function RemoteSnapshotBrowser({
  transport,
}: RemoteSnapshotBrowserProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState<RemoteSnapshotEntry | null>(null);
  const [restoring, setRestoring] = useState(false);

  const snapshots = useQuery({
    queryKey: queryKeys.remoteSnapshots(transport),
    queryFn: () => settingsApi.syncListRemoteSnapshots(transport!),
    enabled: open && transport !== null,
    staleTime: 0,
  });
  const current = useQuery({
    queryKey: queryKeys.contentSummary,
    queryFn: () => backupsApi.getContentSummary(),
    enabled: selected !== null,
    staleTime: 0,
  });

  if (!transport) return null;

  const close = () => {
    if (restoring) return;
    setOpen(false);
    setSelected(null);
  };

  const restore = async () => {
    if (!selected?.manifestPath) return;
    setRestoring(true);
    try {
      const backupId = await settingsApi.syncRestoreRemoteSnapshot(
        transport,
        selected.manifestPath,
      );
      toast.success(t("remoteSnapshots.restored"), {
        description: backupId
          ? t("syncConflict.backupCreated", { id: backupId })
          : undefined,
        duration: 8000,
        closeButton: true,
      });
      setOpen(false);
      setSelected(null);
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("remoteSnapshots.restoreFailed", {
          error: extractErrorMessage(error),
        }),
      );
    } finally {
      setRestoring(false);
    }
  };

  const entries = snapshots.data ?? [];

  return (
    <>
      <div className="mt-4 flex items-center justify-between gap-3">
        <p className="text-xs text-muted-foreground">
          {t("remoteSnapshots.hint")}
        </p>
        <Button
          variant="outline"
          size="sm"
          className="shrink-0"
          onClick={() => setOpen(true)}
        >
          <History className="mr-1 h-4 w-4" />
          {t("remoteSnapshots.open")}
        </Button>
      </div>
      <Dialog open={open} onOpenChange={(next) => !next && close()}>
        <DialogContent className="max-w-lg" zIndex="alert">
          <DialogHeader>
            <DialogTitle>{t("remoteSnapshots.title")}</DialogTitle>
            <DialogDescription>
              {t("remoteSnapshots.description")}
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-80 space-y-1.5 overflow-y-auto px-1">
            {snapshots.isLoading ? (
              <div className="flex items-center gap-2 py-2 text-sm text-muted-foreground">
                <Loader2 className="h-4 w-4 animate-spin" />
                {t("remoteSnapshots.loading")}
              </div>
            ) : snapshots.isError ? (
              <p className="py-2 text-sm text-destructive">
                {extractErrorMessage(snapshots.error)}
              </p>
            ) : entries.length === 0 ? (
              <p className="py-2 text-sm text-muted-foreground">
                {t("remoteSnapshots.empty")}
              </p>
            ) : (
              entries.map((entry) => (
                <div
                  key={entry.manifestPath ?? "current"}
                  className={`flex items-center justify-between gap-2 rounded-lg px-3 py-2 text-sm ${
                    selected?.manifestPath === entry.manifestPath &&
                    entry.manifestPath
                      ? "bg-primary/10"
                      : "bg-muted/30"
                  }`}
                >
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium">
                      {formatDate(entry.createdAt)} · {entry.deviceName}
                      {entry.manifestPath === null && (
                        <span className="ml-2 rounded bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground">
                          {t("remoteSnapshots.current")}
                        </span>
                      )}
                      {entry.encrypted && (
                        <Lock
                          className="ml-1 inline h-3 w-3 text-muted-foreground"
                          aria-label={t("remoteSnapshots.encrypted")}
                        />
                      )}
                    </div>
                    <div className="text-xs text-muted-foreground">
                      {entry.summary
                        ? t("settings.backupManager.counts", {
                            providers: entry.summary.providers,
                            mcp: entry.summary.mcpServers,
                          })
                        : t("remoteSnapshots.noCounts")}
                      {entry.schemaVersion != null &&
                        ` · ${t("settings.backupManager.schemaVersion", {
                          version: entry.schemaVersion,
                        })}`}
                    </div>
                  </div>
                  {entry.manifestPath !== null && (
                    <Button
                      variant="ghost"
                      size="sm"
                      className="h-7 px-2 text-xs"
                      disabled={!entry.compatible || restoring}
                      title={
                        entry.compatible
                          ? undefined
                          : t("remoteSnapshots.tooNew")
                      }
                      onClick={() => setSelected(entry)}
                    >
                      <RotateCcw className="mr-1 h-3 w-3" />
                      {t("remoteSnapshots.restore")}
                    </Button>
                  )}
                </div>
              ))
            )}
          </div>
          {selected && (
            <div className="space-y-2 px-1">
              {selected.summary && (
                <ContentSummaryDiff
                  current={current.data}
                  incoming={selected.summary}
                  currentLabel={t("settings.backupManager.diffCurrent")}
                  incomingLabel={t("remoteSnapshots.snapshot")}
                />
              )}
              <p className="text-xs text-muted-foreground">
                {t("remoteSnapshots.confirmHint")}
              </p>
            </div>
          )}
          <DialogFooter>
            <Button variant="outline" onClick={close} disabled={restoring}>
              {t("common.close")}
            </Button>
            {selected && (
              <Button onClick={() => void restore()} disabled={restoring}>
                {restoring && <Loader2 className="mr-1 h-4 w-4 animate-spin" />}
                {t("remoteSnapshots.confirmRestore")}
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
