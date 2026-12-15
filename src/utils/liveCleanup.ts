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
    lines.push(
      t("settings.liveCleanup.backups", { paths: report.backups.join(", ") }),
    );
  }
  return lines;
}

/** Tell the user which live-config entries were removed, if any. */
export function notifyLiveCleanup(
  t: TFunction,
  report: LiveCleanupReport | undefined,
): void {
  const lines = describeLiveCleanup(t, report);
  if (lines.length === 0) return;
  toast.info(t("settings.liveCleanup.title"), {
    description: lines.join("\n"),
    classNames: { description: "whitespace-pre-line break-all" },
    duration: 12000,
    closeButton: true,
  });
}
