/**
 * Session manager and session trash.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { SessionExportFormat, SessionTrashEntry } from "../sessionTrash";
import type { DeleteSessionOptions, DeleteSessionResult } from "../sessions";
import type {
  SessionManagerConfig,
  SessionManagerSettings,
  SessionMessage,
  SessionMessagePage,
  SessionMeta,
  SessionProviderScanStatus,
  SessionSearchHit,
} from "@/types";

export interface SessionsCommands {
  delete_session: {
    args: {
      providerId: string;
      sessionId: string;
      sourcePath: string;
      /** Skip the trash (CCS-722). */
      permanent?: boolean;
    };
    result: boolean;
  };
  delete_sessions: {
    args: { items: DeleteSessionOptions[] };
    result: DeleteSessionResult[];
  };
  export_session: {
    args: {
      providerId: string;
      sessionId: string;
      sourcePath: string;
      format: SessionExportFormat;
      title?: string;
      projectDir?: string;
    };
    result: string | null;
  };
  get_session_manager_settings: {
    args: void;
    result: SessionManagerConfig;
  };
  get_session_messages: {
    args: { providerId: string; sourcePath: string };
    result: SessionMessage[];
  };
  get_session_messages_page: {
    args: {
      providerId: string;
      sourcePath: string;
      offset: number;
      limit: number;
    };
    result: SessionMessagePage;
  };
  get_session_scan_status: {
    args: void;
    result: SessionProviderScanStatus[];
  };
  launch_session_terminal: {
    args: {
      providerId: string;
      sessionId: string;
      cwd: string | null | undefined;
      customConfig: string | null | undefined;
    };
    result: boolean;
  };
  list_session_trash: {
    args: void;
    result: SessionTrashEntry[];
  };
  list_sessions: {
    args: void;
    result: SessionMeta[];
  };
  purge_session_trash: {
    args: { id?: string };
    result: number;
  };
  restore_session_from_trash: {
    args: { id: string };
    result: SessionTrashEntry;
  };
  save_session_manager_settings: {
    args: { settings: SessionManagerSettings };
    result: boolean;
  };
  search_sessions: {
    args: { query: string; providerId?: string; limit?: number };
    result: SessionSearchHit[];
  };
}
