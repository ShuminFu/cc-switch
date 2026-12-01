/**
 * Session trash and export (CCS-722). Deleting a session moves it to the
 * app trash for 30 days; exports are redacted on the backend.
 */
import { typedInvoke } from "./commands";
import type { SessionTrashEntry } from "@/types/generated/ipc";
export type { SessionTrashEntry } from "@/types/generated/ipc";

export type SessionExportFormat = "markdown" | "html" | "json";

export interface SessionExportRequest {
  providerId: string;
  sessionId: string;
  sourcePath: string;
  format: SessionExportFormat;
  title?: string;
  projectDir?: string;
}

export const sessionTrashApi = {
  async list(): Promise<SessionTrashEntry[]> {
    return await typedInvoke("list_session_trash");
  },
  async restore(id: string): Promise<SessionTrashEntry> {
    return await typedInvoke("restore_session_from_trash", { id });
  },
  /** Permanently delete one entry, or the whole trash without `id`. */
  async purge(id?: string): Promise<number> {
    return await typedInvoke("purge_session_trash", { id });
  },
  /** Shows a save dialog; resolves to the written path or null. */
  async exportSession(request: SessionExportRequest): Promise<string | null> {
    return await typedInvoke("export_session", { ...request });
  },
};
