import { useTranslation } from "react-i18next";
import { GitCompare, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ContentSummaryDiff } from "@/components/settings/ContentSummaryDiff";
import type { SyncConflictInfo } from "@/lib/syncConflict";
import { formatDate } from "./format";

interface SyncConflictDialogProps {
  open: boolean;
  info: SyncConflictInfo | null;
  busy: "keep_local" | "take_remote" | null;
  onKeepLocal: () => void;
  onTakeRemote: () => void;
  onCancel: () => void;
}

function Side({
  title,
  side,
}: {
  title: string;
  side: SyncConflictInfo["local"] | null | undefined;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-1 rounded-lg border border-border bg-muted/40 p-3 text-xs">
      <p className="font-medium text-foreground">{title}</p>
      {side ? (
        <dl className="grid grid-cols-[auto_1fr] gap-x-2 gap-y-0.5 text-muted-foreground">
          <dt>{t("syncConflict.device")}</dt>
          <dd className="truncate">{side.deviceName}</dd>
          <dt>{t("syncConflict.time")}</dt>
          <dd>{side.createdAt ? formatDate(side.createdAt) : "—"}</dd>
          <dt>{t("syncConflict.schema")}</dt>
          <dd>
            {side.schemaVersion ?? "?"}
            {side.appVersion ? ` (v${side.appVersion})` : ""}
          </dd>
        </dl>
      ) : (
        <p className="text-muted-foreground">{t("syncConflict.noRemote")}</p>
      )}
    </div>
  );
}

/**
 * Local and remote both changed since the last sync (SYNC-F1): show who
 * changed what and let the user pick a side. "Take remote" makes a safety
 * backup of the local database before importing.
 */
export function SyncConflictDialog({
  open,
  info,
  busy,
  onKeepLocal,
  onTakeRemote,
  onCancel,
}: SyncConflictDialogProps) {
  const { t } = useTranslation();
  const schemaTooNew =
    !!info?.remote?.schemaVersion &&
    !!info.local.schemaVersion &&
    info.remote.schemaVersion > info.local.schemaVersion;
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next && !busy) onCancel();
      }}
    >
      <DialogContent className="max-w-lg" zIndex="alert">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <GitCompare className="h-5 w-5 text-amber-500" />
            {t("syncConflict.title")}
          </DialogTitle>
          <DialogDescription>
            {info?.localChanged
              ? t("syncConflict.bothChanged")
              : t("syncConflict.remoteChanged")}
          </DialogDescription>
        </DialogHeader>
        {info && (
          <div className="space-y-3 px-1">
            <div className="grid grid-cols-2 gap-2">
              <Side title={t("syncConflict.local")} side={info.local} />
              <Side title={t("syncConflict.remote")} side={info.remote} />
            </div>
            {info.remote?.summary ? (
              <ContentSummaryDiff
                current={info.local.summary}
                incoming={info.remote.summary}
                currentLabel={t("syncConflict.local")}
                incomingLabel={t("syncConflict.remote")}
              />
            ) : (
              <p className="text-xs text-muted-foreground">
                {t("syncConflict.noRemoteCounts")}
              </p>
            )}
            {schemaTooNew && (
              <p className="text-xs font-medium text-destructive">
                {t("syncConflict.schemaTooNew")}
              </p>
            )}
            <p className="text-xs text-muted-foreground">
              {t("syncConflict.takeRemoteHint")}
            </p>
          </div>
        )}
        <DialogFooter className="flex flex-wrap gap-2 sm:justify-end">
          <Button variant="outline" onClick={onCancel} disabled={!!busy}>
            {t("common.cancel")}
          </Button>
          <Button
            variant="outline"
            onClick={onTakeRemote}
            disabled={!!busy || !info?.remote || schemaTooNew}
          >
            {busy === "take_remote" && (
              <Loader2 className="mr-1 h-4 w-4 animate-spin" />
            )}
            {t("syncConflict.takeRemote")}
          </Button>
          <Button variant="destructive" onClick={onKeepLocal} disabled={!!busy}>
            {busy === "keep_local" && (
              <Loader2 className="mr-1 h-4 w-4 animate-spin" />
            )}
            {t("syncConflict.keepLocal")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
