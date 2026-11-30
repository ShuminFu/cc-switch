import { invoke } from "@/lib/tauri";
import { commands } from "@/types/generated/commands";
import type { SessionSearchHit } from "@/types/generated/SessionSearchHit";
import type { SessionSearchStatus } from "@/types/generated/SessionSearchStatus";
import type { SessionMessage, SessionMeta } from "@/types";

export type { SessionSearchHit, SessionSearchStatus };

export interface DeleteSessionOptions {
  providerId: string;
  sessionId: string;
  sourcePath: string;
}

export interface DeleteSessionResult extends DeleteSessionOptions {
  success: boolean;
  error?: string;
}

export const sessionsApi = {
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

  /** UX-11: full-text search across session messages. */
  search: (query: string, limit?: number) =>
    commands.searchSessions(query, limit),
  searchStatus: () => commands.getSessionSearchStatus(),
  setSearchEnabled: (enabled: boolean) =>
    commands.setSessionSearchEnabled(enabled),

  async launchTerminal(options: {
    command: string;
    cwd?: string | null;
    customConfig?: string | null;
  }): Promise<boolean> {
    const { command, cwd, customConfig } = options;
    return await invoke("launch_session_terminal", {
      command,
      cwd,
      customConfig,
    });
  },
};
