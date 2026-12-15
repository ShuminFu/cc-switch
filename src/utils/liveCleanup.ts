import type { TFunction } from "i18next";
import { toast } from "sonner";
import type { LiveCleanupReport } from "@/lib/api/settings";

/**
 * Lines describing what a restore, import or cloud download removed from the
 * live app configs; empty when it removed nothing (CCS-205).
 */
export function describeLiveCleanup(
  t: TFunction,
  report: LiveCleanupReport | undefined,
): string[] {
  if (!report) return [];
  const lines: string[] = [];
  if (report.mcpServers.length > 0) {
    lines.push(
      t("settings.liveCleanup.mcpServers", {
        ids: report.mcpServers.join(", "),
      }),
    );
  }
  const providers = Object.entries(report.providers).flatMap(([app, ids]) =>
    ids.map((id) => `${app}/${id}`),
  );
  if (providers.length > 0) {
    lines.push(
      t("settings.liveCleanup.providers", { ids: providers.join(", ") }),
    );
  }
  if (report.backups.length > 0) {
    lines.push(backupsLine(t, report.backups));
  }
  return lines;
}

function backupsLine(t: TFunction, backups: string[]): string {
  return t("settings.liveCleanup.backups", { paths: backups.join(", ") });
}

function removedAnything(report: LiveCleanupReport | undefined): boolean {
  return (
    !!report &&
    (report.mcpServers.length > 0 ||
      Object.values(report.providers).some((ids) => ids.length > 0))
  );
}

/**
 * Tell the user which live-config entries were removed, if any. Backups alone
 * mean every removal failed; `notifyLiveSyncWarning` lists them with the
 * reason instead.
 */
export function notifyLiveCleanup(
  t: TFunction,
  report: LiveCleanupReport | undefined,
): void {
  if (!removedAnything(report)) return;
  const lines = describeLiveCleanup(t, report);
  toast.info(t("settings.liveCleanup.title"), {
    description: lines.join("\n"),
    classNames: { description: "whitespace-pre-line break-all" },
    duration: 12000,
    closeButton: true,
  });
}

/**
 * Warn that a restore, import or cloud download went through but updating
 * the live app configs did not: `warning` is the reason the backend returned
 * (CCS-205 follow-up). When no removal succeeded, the backups taken for them
 * are listed here, as no other toast shows them then.
 */
export function notifyLiveSyncWarning(
  t: TFunction,
  title: string,
  warning: string | undefined,
  report: LiveCleanupReport | undefined,
): void {
  const lines = warning ? [warning] : [];
  if (report && report.backups.length > 0 && !removedAnything(report)) {
    lines.push(backupsLine(t, report.backups));
  }
  toast.warning(title, {
    description: lines.length > 0 ? lines.join("\n") : undefined,
    classNames: { description: "whitespace-pre-line break-all" },
    duration: 12000,
    closeButton: true,
  });
}
