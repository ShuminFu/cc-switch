import { invoke } from "@tauri-apps/api/core";
import type { SessionMessage, SessionMeta } from "@/types";

export interface DeleteSessionOptions {
  providerId: string;
  sessionId: string;
  sourcePath: string;
}

export interface DeleteSessionResult extends DeleteSessionOptions {
  success: boolean;
  error?: string;
}

/** UX-07: one session whose messages match a content search. */
export interface SessionSearchHit {
  providerId: string;
  sessionId: string;
  sourcePath: string;
  snippet: string;
}

/** FEAT-16 */
export type SessionExportFormat = "markdown" | "json";

export const sessionsApi = {
  /** Shows a save dialog and writes the redacted transcript; `null` if cancelled. */
  async exportToFile(options: {
    meta: {
      providerId: string;
      sessionId: string;
      title?: string | null;
      projectDir?: string | null;
    };
    sourcePath: string;
    format: SessionExportFormat;
  }): Promise<string | null> {
    return await invoke("export_session_to_file", options);
  },

  async searchContents(
    query: string,
    limit?: number,
  ): Promise<SessionSearchHit[]> {
    return await invoke("search_session_contents", { query, limit });
  },

  async list(): Promise<SessionMeta[]> {
    return await invoke("list_sessions");
  },

  async getMessages(
    providerId: string,
    sourcePath: string,
  ): Promise<SessionMessage[]> {
    return await invoke("get_session_messages", { providerId, sourcePath });
  },

  async delete(options: DeleteSessionOptions): Promise<boolean> {
    const { providerId, sessionId, sourcePath } = options;
    return await invoke("delete_session", {
      providerId,
      sessionId,
      sourcePath,
    });
  },

  async deleteMany(
    items: DeleteSessionOptions[],
  ): Promise<DeleteSessionResult[]> {
    return await invoke("delete_sessions", { items });
  },

  async launchTerminal(options: {
    command: string;
    cwd?: string | null;
    customConfig?: string | null;
    /** FEAT-10: app the session belongs to, used to match directory rules */
    app?: string | null;
  }): Promise<boolean> {
    const { command, cwd, customConfig, app } = options;
    return await invoke("launch_session_terminal", {
      command,
      cwd,
      customConfig,
      app,
    });
  },
};
