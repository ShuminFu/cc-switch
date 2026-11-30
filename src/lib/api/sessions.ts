import { invoke } from "@tauri-apps/api/core";
import type { SessionMessage, SessionMessagesPage, SessionMeta } from "@/types";

export interface DeleteSessionOptions {
  providerId: string;
  sessionId: string;
  sourcePath: string;
}

export interface DeleteSessionResult extends DeleteSessionOptions {
  success: boolean;
  error?: string;
}

/** 某个会话来源扫描失败（SESS-07） */
export interface SessionScanIssue {
  providerId: string;
  error: string;
}

export interface SessionAnnotation {
  providerId: string;
  sourcePath: string;
  pinned: boolean;
  tags: string[];
  updatedAt: number;
}

export const annotationKey = (providerId: string, sourcePath: string) =>
  `${providerId}::${sourcePath}`;

export const sessionsApi = {
  async list(): Promise<SessionMeta[]> {
    return await invoke("list_sessions");
  },

  /** 最近一次 list() 扫描中失败的来源 */
  async scanIssues(): Promise<SessionScanIssue[]> {
    return await invoke("get_session_scan_issues");
  },

  async getMessages(
    providerId: string,
    sourcePath: string,
    mask = false,
  ): Promise<SessionMessage[]> {
    return await invoke("get_session_messages", {
      providerId,
      sourcePath,
      mask,
    });
  },

  /** 分页读取消息（SESS-04）：超大会话先显示第一页 */
  async getMessagesPage(
    providerId: string,
    sourcePath: string,
    offset: number,
    limit: number,
    mask = false,
  ): Promise<SessionMessagesPage> {
    return await invoke("get_session_messages_page", {
      providerId,
      sourcePath,
      offset,
      limit,
      mask,
    });
  },

  /** 取被截断消息的完整内容（SESS-04） */
  async getFullMessage(
    providerId: string,
    sourcePath: string,
    index: number,
    mask = false,
  ): Promise<string> {
    return await invoke("get_session_message_full", {
      providerId,
      sourcePath,
      index,
      mask,
    });
  },

  /** 导出会话（FEAT-03）。给 filePath 时写文件并返回路径，否则返回文本 */
  async exportSession(options: {
    providerId: string;
    sourcePath: string;
    format: "markdown" | "jsonl";
    mask?: boolean;
    title?: string;
    filePath?: string | null;
  }): Promise<string> {
    return await invoke("export_session", {
      providerId: options.providerId,
      sourcePath: options.sourcePath,
      format: options.format,
      mask: options.mask ?? true,
      title: options.title ?? null,
      filePath: options.filePath ?? null,
    });
  },

  /** 把多个会话导出到一个文件（FEAT-03），返回导出数量 */
  async exportSessions(options: {
    items: {
      providerId: string;
      sessionId: string;
      sourcePath: string;
      title?: string;
    }[];
    format: "markdown" | "jsonl";
    filePath: string;
    mask?: boolean;
  }): Promise<number> {
    return await invoke("export_sessions", {
      items: options.items,
      format: options.format,
      mask: options.mask ?? true,
      filePath: options.filePath,
    });
  },

  /** 各来源会话的磁盘占用（FEAT-04） */
  async diskUsage(): Promise<
    { providerId: string; sessions: number; bytes: number }[]
  > {
    return await invoke("get_session_disk_usage");
  },

  /** 会话置顶 / 标签（FEAT-04，仅存于 CC Switch 数据库） */
  async listAnnotations(): Promise<SessionAnnotation[]> {
    return await invoke("list_session_annotations");
  },

  async setAnnotation(input: {
    providerId: string;
    sourcePath: string;
    pinned: boolean;
    tags: string[];
  }): Promise<SessionAnnotation | null> {
    return await invoke("set_session_annotation", input);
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
  }): Promise<boolean> {
    const { command, cwd, customConfig } = options;
    return await invoke("launch_session_terminal", {
      command,
      cwd,
      customConfig,
    });
  },
};
