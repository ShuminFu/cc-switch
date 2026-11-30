import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { DatabaseZap } from "lucide-react";

import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { dbIntegrityApi, type IntegrityReport } from "@/lib/api/dbIntegrity";
import { settingsApi } from "@/lib/api/settings";

type Busy = "restore" | "export" | "fresh" | null;

/**
 * SR-05: shown when the background `PRAGMA quick_check` finds problems.
 * Offers: restore the latest healthy backup, export the readable rows, or
 * start fresh (the damaged file is kept in the backups folder).
 */
export function DatabaseIntegrityDialog() {
  const { t } = useTranslation();
  const [report, setReport] = useState<IntegrityReport | null>(null);
  const [busy, setBusy] = useState<Busy>(null);
  const [confirmFresh, setConfirmFresh] = useState(false);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    dbIntegrityApi
      .status()
      .then((r) => {
        if (!cancelled && r && !r.ok) setReport(r);
      })
      .catch(() => undefined);
    listen<IntegrityReport>("db-integrity-failed", (event) => {
      if (!event.payload.ok) setReport(event.payload);
    })
      .then((fn) => {
        unlisten = fn;
        if (cancelled) fn();
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  if (!report || report.ok) return null;

  const fail = (e: unknown) =>
    toast.error(
      t("dbIntegrity.failed", {
        error: e instanceof Error ? e.message : String(e),
      }),
    );

  const restore = async () => {
    setBusy("restore");
    try {
      const name = await dbIntegrityApi.restoreLatestBackup();
      toast.success(t("dbIntegrity.restored", { name }));
      await settingsApi.restart();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  const exportReadable = async () => {
    setBusy("export");
    try {
      const path = await settingsApi.saveFileDialog("cc-switch-recovered.sql");
      if (!path) return;
      const result = await dbIntegrityApi.exportReadable(path);
      toast.success(
        t("dbIntegrity.exported", {
          rows: result.rows,
          tables: result.tables,
          skipped: result.skipped.length,
        }),
      );
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  const startFresh = async () => {
    if (!confirmFresh) {
      setConfirmFresh(true);
      return;
    }
    setBusy("fresh");
    try {
      await dbIntegrityApi.startFresh();
      toast.success(t("dbIntegrity.freshDone"));
      await settingsApi.restart();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && setReport(null)}>
      <DialogContent className="max-w-lg" data-testid="db-integrity-dialog">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <DatabaseZap className="h-5 w-5 text-destructive" />
            {t("dbIntegrity.title")}
          </DialogTitle>
          <DialogDescription>{t("dbIntegrity.description")}</DialogDescription>
        </DialogHeader>
        <pre className="max-h-32 overflow-auto rounded bg-muted p-2 text-xs">
          {report.problems.join("\n")}
        </pre>
        <p className="text-sm text-muted-foreground">
          {report.latestBackup
            ? t("dbIntegrity.backupAvailable", { name: report.latestBackup })
            : t("dbIntegrity.noBackup")}
        </p>
        {confirmFresh && (
          <p className="text-sm text-destructive">
            {t("dbIntegrity.freshConfirm")}
          </p>
        )}
        <DialogFooter className="flex-wrap gap-2">
          <Button
            variant="outline"
            disabled={busy !== null}
            onClick={() => void exportReadable()}
          >
            {t("dbIntegrity.export")}
          </Button>
          <Button
            variant="destructive"
            disabled={busy !== null}
            onClick={() => void startFresh()}
          >
            {confirmFresh
              ? t("dbIntegrity.freshConfirmButton")
              : t("dbIntegrity.fresh")}
          </Button>
          <Button
            disabled={busy !== null || !report.latestBackup}
            onClick={() => void restore()}
          >
            {t("dbIntegrity.restore")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
