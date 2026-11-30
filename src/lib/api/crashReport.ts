import { commands } from "@/types/generated/commands";
import type { CrashReportPreview } from "@/types/generated/CrashReportPreview";

export type { CrashReportPreview };

/** SR-04: opt-in crash reports and "copy diagnostics". */
export const crashReportApi = {
  preview: () => commands.getCrashReportPreview(),
  send: (payload: string) => commands.sendCrashReport(payload),
  diagnostics: () => commands.getCrashDiagnostics(),
};
