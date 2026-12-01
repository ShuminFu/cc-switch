import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Bug, Download, FileText, FolderOpen, Loader2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { settingsApi } from "@/lib/api";
import { doctorApi, type CrashReport } from "@/lib/api/doctor";
import { useExportDiagnostics } from "@/hooks/useExportDiagnostics";
import { notifyError } from "@/lib/errors/notify";

interface CrashRecoveryDialogProps {
  /** 已脱敏的崩溃摘要；null 时不显示 */
  summary: string | null;
  onClose: () => void;
}

/**
 * 崩溃恢复提示（PLAT-F4）：上次运行崩溃后启动时显示，可查看崩溃日志、
 * 导出诊断包，或打开预填（已脱敏）的 GitHub issue。
 */
export function CrashRecoveryDialog({
  summary,
  onClose,
}: CrashRecoveryDialogProps) {
  const { t } = useTranslation();
  const { exportBundle, isExporting } = useExportDiagnostics();
  const [report, setReport] = useState<CrashReport | null>(null);
  const [showLog, setShowLog] = useState(false);
  const [loading, setLoading] = useState(false);

  const loadReport = async (): Promise<CrashReport | null> => {
    if (report) return report;
    if (!summary) return null;
    setLoading(true);
    try {
      const next = await doctorApi.getCrashReport(summary);
      setReport(next);
      return next;
    } catch (error) {
      notifyError(t("crash.loadFailed"), error);
      return null;
    } finally {
      setLoading(false);
    }
  };

  const viewLog = async () => {
    if (await loadReport()) setShowLog(true);
  };

  const openIssue = async () => {
    const next = await loadReport();
    if (!next) return;
    try {
      await settingsApi.openExternal(next.issueUrl);
    } catch (error) {
      notifyError(t("crash.openIssueFailed"), error);
    }
  };

  return (
    <Dialog
      open={summary !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent className="max-w-2xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Bug className="h-5 w-5 text-red-500" aria-hidden />
            {t("crash.lastRunTitle")}
          </DialogTitle>
          <DialogDescription>
            {t("crash.recoveryDescription")}
          </DialogDescription>
        </DialogHeader>
        <pre className="max-h-24 overflow-auto whitespace-pre-wrap break-all rounded-md bg-muted p-2 text-xs">
          {summary?.split("\n")[0]}
        </pre>
        {showLog && (
          <pre
            className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded-md bg-muted p-2 text-[11px]"
            data-testid="crash-log-tail"
          >
            {report?.logTail ?? t("crash.noLog")}
          </pre>
        )}
        <p className="text-xs text-muted-foreground">
          {t("crash.redactedNote")}
        </p>
        <DialogFooter className="flex-wrap gap-2 sm:justify-between">
          <div className="flex flex-wrap gap-2">
            <Button
              variant="outline"
              size="sm"
              onClick={() => void viewLog()}
              disabled={loading}
            >
              {loading ? (
                <Loader2 className="mr-1 h-4 w-4 animate-spin" />
              ) : (
                <FileText className="mr-1 h-4 w-4" />
              )}
              {t("crash.view")}
            </Button>
            <Button
              variant="outline"
              size="sm"
              onClick={() => void exportBundle()}
              disabled={isExporting}
            >
              {isExporting ? (
                <Loader2 className="mr-1 h-4 w-4 animate-spin" />
              ) : (
                <Download className="mr-1 h-4 w-4" />
              )}
              {t("crash.exportBundle")}
            </Button>
            <Button
              variant="outline"
              size="sm"
              onClick={() => void openIssue()}
              disabled={loading}
            >
              {t("crash.openIssue")}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void settingsApi.openAppConfigFolder()}
            >
              <FolderOpen className="mr-1 h-4 w-4" />
              {t("crash.openLogFolder")}
            </Button>
          </div>
          <Button size="sm" onClick={onClose}>
            {t("common.close")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
