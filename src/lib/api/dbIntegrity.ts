import { commands } from "@/types/generated/commands";
import type { IntegrityReport } from "@/types/generated/IntegrityReport";
import type { ReadableExport } from "@/types/generated/ReadableExport";

export type { IntegrityReport, ReadableExport };

/** SR-05: database integrity check and recovery. */
export const dbIntegrityApi = {
  status: () => commands.getDbIntegrityStatus(),
  check: () => commands.checkDbIntegrity(),
  restoreLatestBackup: () => commands.recoverDbFromBackup(),
  exportReadable: (path: string) => commands.exportReadableDb(path),
  startFresh: () => commands.recoverDbStartFresh(),
};
