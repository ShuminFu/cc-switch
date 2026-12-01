import { typedInvoke } from "./commands";
import type {
  SessionManagerConfig,
  SessionManagerSettings,
  SessionMessage,
  SessionMessagePage,
  SessionMeta,
  SessionProviderScanStatus,
  SessionSearchHit,
} from "@/types";
import type { DeleteSessionResult } from "@/types/generated/ipc";
export type { DeleteSessionResult } from "@/types/generated/ipc";

export interface DeleteSessionOptions {
  providerId: string;
  sessionId: string;
  sourcePath: string;
}

export const sessionsApi = {
  async list(): Promise<SessionMeta[]> {
    return await typedInvoke("list_sessions");
  },

  /** Per-provider status (errors, counts) of the most recent `list` scan. */
  async getScanStatus(): Promise<SessionProviderScanStatus[]> {
    return await typedInvoke("get_session_scan_status");
  },

  async getSettings(): Promise<SessionManagerConfig> {
    return await typedInvoke("get_session_manager_settings");
  },

  async saveSettings(settings: SessionManagerSettings): Promise<boolean> {
    return await typedInvoke("save_session_manager_settings", { settings });
  },

  /** Backend full-text search over titles, directories and transcripts. */
  async search(
    query: string,
    providerId?: string,
    limit?: number,
  ): Promise<SessionSearchHit[]> {
    return await typedInvoke("search_sessions", { query, providerId, limit });
  },

  async getMessagesPage(
    providerId: string,
    sourcePath: string,
    offset: number,
    limit: number,
  ): Promise<SessionMessagePage> {
    return await typedInvoke("get_session_messages_page", {
      providerId,
      sourcePath,
      offset,
      limit,
    });
  },

  async getMessages(
    providerId: string,
    sourcePath: string,
  ): Promise<SessionMessage[]> {
    return await typedInvoke("get_session_messages", {
      providerId,
      sourcePath,
    });
  },

  async delete(options: DeleteSessionOptions): Promise<boolean> {
    const { providerId, sessionId, sourcePath } = options;
    return await typedInvoke("delete_session", {
      providerId,
      sessionId,
      sourcePath,
    });
  },

  async deleteMany(
    items: DeleteSessionOptions[],
  ): Promise<DeleteSessionResult[]> {
    return await typedInvoke("delete_sessions", { items });
  },

  async launchTerminal(options: {
    providerId: string;
    sessionId: string;
    cwd?: string | null;
    customConfig?: string | null;
  }): Promise<boolean> {
    const { providerId, sessionId, cwd, customConfig } = options;
    return await typedInvoke("launch_session_terminal", {
      providerId,
      sessionId,
      cwd,
      customConfig,
    });
  },
};
