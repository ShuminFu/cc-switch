import { typedInvoke } from "./commands";
import type { DiagnosticsExport } from "@/types/generated/ipc";

export type { DiagnosticsExport };

/** Diagnostics bundle (CCS-1047). Imported by the lazy About card only. */
export const diagnosticsApi = {
  /** Asks for a destination and writes the redacted zip; `null` if cancelled. */
  async exportBundle(): Promise<DiagnosticsExport | null> {
    return await typedInvoke("export_diagnostics");
  },
};
