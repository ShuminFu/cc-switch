import { invoke } from "@tauri-apps/api/core";
import type {
  SessionManagerConfig,
  SessionManagerSettings,
  SessionMessage,
  SessionMessagePage,
  SessionMeta,
  SessionProviderScanStatus,
  SessionSearchHit,
} from "@/types";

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

  /** Per-provider status (errors, counts) of the most recent `list` scan. */
  async getScanStatus(): Promise<SessionProviderScanStatus[]> {
    return await invoke("get_session_scan_status");
  },

  async getSettings(): Promise<SessionManagerConfig> {
    return await invoke("get_session_manager_settings");
  },

  async saveSettings(settings: SessionManagerSettings): Promise<boolean> {
    return await invoke("save_session_manager_settings", { settings });
  },

  /** Backend full-text search over titles, directories and transcripts. */
  async search(
    query: string,
    providerId?: string,
    limit?: number,
  ): Promise<SessionSearchHit[]> {
    return await invoke("search_sessions", { query, providerId, limit });
  },

  async getMessagesPage(
    providerId: string,
    sourcePath: string,
    offset: number,
    limit: number,
  ): Promise<SessionMessagePage> {
    return await invoke("get_session_messages_page", {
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
    providerId: string;
    sessionId: string;
    cwd?: string | null;
    customConfig?: string | null;
  }): Promise<boolean> {
    const { providerId, sessionId, cwd, customConfig } = options;
    return await invoke("launch_session_terminal", {
      providerId,
      sessionId,
      cwd,
      customConfig,
    });
  },
};
