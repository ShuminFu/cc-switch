import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { Download, Loader2, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { providersApi, proxyApi, type AppId } from "@/lib/api";
import { deleteEnvVars } from "@/lib/api/env";
import {
  doctorApi,
  type DoctorCheck,
  type DoctorFix,
  type DoctorSeverity,
} from "@/lib/api/doctor";
import {
  DOCTOR_QUERY_KEY,
  sortChecks,
  useDoctorReport,
} from "@/hooks/useDoctor";
import { useExportDiagnostics } from "@/hooks/useExportDiagnostics";
import { useOptionalUpdate } from "@/contexts/UpdateContext";
import { queryKeys } from "@/lib/query/keys";
import { notifyError } from "@/lib/errors/notify";
import { getAppLabel } from "@/config/appConfig";
import { OPEN_APP_EVENT } from "@/lib/health";
import { SeverityIcon } from "./SeverityIcon";
import { ConfigLocationsTable } from "./ConfigLocationsTable";
import { LogViewer } from "./LogViewer";

/** 需要确认的修复：会改写文件、删除环境变量或重新写入 live 配置 */
const CONFIRM_FIXES: ReadonlySet<DoctorFix> = new Set<DoctorFix>([
  "normalizeText",
  "removeEnvVars",
  "reapplyProvider",
]);

const appLabel = (app: string | null) => (app ? getAppLabel(app as AppId) : "");

interface PendingConfirm {
  check: DoctorCheck;
  fix: DoctorFix;
}

export function DoctorPanel() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: report, isFetching, refetch, error } = useDoctorReport();
  const { exportBundle, isExporting } = useExportDiagnostics();
  const update = useOptionalUpdate();
  const [busy, setBusy] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<PendingConfirm | null>(null);

  const checks = useMemo(() => sortChecks(report?.checks ?? []), [report]);
  const problems = checks.filter(
    (c) => c.severity === "error" || c.severity === "warning",
  );
  const infos = checks.filter((c) => c.severity === "info");

  const overall: DoctorSeverity = report?.overall ?? "ok";

  const recheck = async () => {
    await refetch();
  };

  const executeFix = async (check: DoctorCheck, fix: DoctorFix) => {
    const key = `${check.id}:${fix}`;
    setBusy(key);
    try {
      let message: string | null = null;
      switch (fix) {
        case "startProxy":
          await proxyApi.startProxyServer();
          await queryClient.invalidateQueries({
            queryKey: queryKeys.proxyStatus,
          });
          break;
        case "removeEnvVars": {
          const conflicts =
            report?.envConflicts.find((e) => e.app === check.app)?.conflicts ??
            [];
          const backup = await deleteEnvVars(conflicts);
          message = backup.backupPath;
          break;
        }
        case "reapplyProvider": {
          const app = (check.app ?? "claude-desktop") as AppId;
          const current = await providersApi.getCurrent(app);
          if (!current) throw new Error(t("doctor.fix.noCurrentProvider"));
          await providersApi.switch(current, app);
          break;
        }
        case "openApp":
          window.dispatchEvent(
            new CustomEvent(OPEN_APP_EVENT, { detail: check.app }),
          );
          return;
        default:
          message = await doctorApi.applyFix(fix, check.target);
      }
      if (fix !== "openFile" && fix !== "openFolder") {
        toast.success(t("doctor.fix.done"), {
          description: message ?? undefined,
          closeButton: true,
        });
        await queryClient.invalidateQueries({ queryKey: DOCTOR_QUERY_KEY });
      }
    } catch (err) {
      notifyError(t("doctor.fix.failed"), err);
    } finally {
      setBusy(null);
    }
  };

  const onFix = (check: DoctorCheck, fix: DoctorFix) => {
    if (CONFIRM_FIXES.has(fix)) {
      setConfirm({ check, fix });
    } else {
      void executeFix(check, fix);
    }
  };

  const renderCheck = (check: DoctorCheck) => (
    <li
      key={check.id}
      className="flex flex-col gap-2 rounded-lg border border-border/60 p-3 sm:flex-row sm:items-start"
      data-testid={`doctor-check-${check.id}`}
    >
      <div className="mt-0.5 shrink-0">
        <SeverityIcon severity={check.severity} />
      </div>
      <div className="min-w-0 flex-1 space-y-1">
        <p className="text-sm font-medium">
          {t(`doctor.codes.${check.code}`, {
            app: appLabel(check.app),
            detail: check.detail ?? "",
          })}
        </p>
        <p className="text-xs text-muted-foreground">
          {t(`doctor.category.${check.category}`)}
          {check.app ? ` · ${appLabel(check.app)}` : ""}
        </p>
        {check.detail && (
          <p className="break-all font-mono text-xs text-muted-foreground">
            {check.detail}
          </p>
        )}
        {check.target && (
          <p className="break-all font-mono text-xs text-muted-foreground/80">
            {check.target}
          </p>
        )}
      </div>
      {check.fixes.length > 0 && (
        <div className="flex shrink-0 flex-wrap gap-2">
          {check.fixes.map((fix) => {
            const key = `${check.id}:${fix}`;
            return (
              <Button
                key={fix}
                size="sm"
                variant="outline"
                disabled={busy !== null}
                onClick={() => onFix(check, fix)}
              >
                {busy === key && (
                  <Loader2 className="mr-1 h-3 w-3 animate-spin" />
                )}
                {t(`doctor.fixes.${fix}`)}
              </Button>
            );
          })}
        </div>
      )}
    </li>
  );

  return (
    <div className="space-y-6">
      <section className="flex flex-col gap-3 rounded-xl border border-border/60 p-4 sm:flex-row sm:items-center">
        <div className="flex items-center gap-3">
          <SeverityIcon severity={overall} className="h-6 w-6" />
          <div>
            <h3 className="text-base font-semibold">
              {t(`doctor.overall.${overall}`)}
            </h3>
            <p className="text-xs text-muted-foreground">
              {report
                ? t("doctor.summary", {
                    problems: problems.length,
                    time: new Date(report.generatedAt).toLocaleTimeString(),
                  })
                : isFetching
                  ? t("doctor.running")
                  : t("doctor.notRun")}
            </p>
          </div>
        </div>
        <div className="flex gap-2 sm:ml-auto">
          <Button
            size="sm"
            variant="outline"
            onClick={() => void recheck()}
            disabled={isFetching}
          >
            {isFetching ? (
              <Loader2 className="mr-1 h-4 w-4 animate-spin" />
            ) : (
              <RefreshCw className="mr-1 h-4 w-4" />
            )}
            {t("doctor.recheck")}
          </Button>
          <Button
            size="sm"
            onClick={() => void exportBundle()}
            disabled={isExporting}
          >
            {isExporting ? (
              <Loader2 className="mr-1 h-4 w-4 animate-spin" />
            ) : (
              <Download className="mr-1 h-4 w-4" />
            )}
            {t("doctor.export.button")}
          </Button>
        </div>
      </section>

      {error && (
        <p className="text-sm text-red-500" role="alert">
          {t("doctor.runFailed", { detail: String(error) })}
        </p>
      )}

      <section className="space-y-2">
        <h4 className="text-sm font-semibold">{t("doctor.problemsTitle")}</h4>
        {report && problems.length === 0 ? (
          <p className="flex items-center gap-2 text-sm text-muted-foreground">
            <SeverityIcon severity="ok" />
            {t("doctor.noProblems")}
          </p>
        ) : (
          <ul className="space-y-2">{problems.map(renderCheck)}</ul>
        )}
        {update?.hasUpdate && update.updateInfo && (
          <p className="flex items-center gap-2 text-sm">
            <SeverityIcon severity="info" />
            {t("doctor.appUpdate", {
              version: update.updateInfo.availableVersion,
            })}
          </p>
        )}
      </section>

      {infos.length > 0 && (
        <section className="space-y-2">
          <h4 className="text-sm font-semibold">{t("doctor.infoTitle")}</h4>
          <ul className="space-y-2">{infos.map(renderCheck)}</ul>
        </section>
      )}

      {report && <ConfigLocationsTable locations={report.locations} />}

      <LogViewer />

      <ConfirmDialog
        isOpen={confirm !== null}
        variant="info"
        title={confirm ? t(`doctor.fixes.${confirm.fix}`) : ""}
        message={
          confirm
            ? t(`doctor.confirm.${confirm.fix}`, {
                app: appLabel(confirm.check.app),
                target: confirm.check.target ?? "",
                detail: confirm.check.detail ?? "",
              })
            : ""
        }
        onConfirm={async () => {
          const pending = confirm;
          setConfirm(null);
          if (pending) await executeFix(pending.check, pending.fix);
        }}
        onCancel={() => setConfirm(null)}
      />
    </div>
  );
}
