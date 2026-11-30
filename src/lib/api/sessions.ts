import { unwrap } from "@/lib/api/invoke";
import {
  commands,
  type DeleteSessionOutcome,
  type DeleteSessionRequest,
  type ProviderScanIssue,
  type SessionAnnotation as GeneratedSessionAnnotation,
  type SessionDiskUsage,
} from "@/lib/api/bindings/sessions";
import type { SessionMessage, SessionMessagesPage, SessionMeta } from "@/types";

// 类型由 Rust 生成（REF-02）
export type DeleteSessionOptions = DeleteSessionRequest;
export type DeleteSessionResult = DeleteSessionOutcome;
/** 某个会话来源扫描失败（SESS-07） */
export type SessionScanIssue = ProviderScanIssue;
export type SessionAnnotation = GeneratedSessionAnnotation;

export const annotationKey = (providerId: string, sourcePath: string) =>
  `${providerId}::${sourcePath}`;

export const sessionsApi = {
  async list(): Promise<SessionMeta[]> {
    return await unwrap(commands.listSessions());
  },

  /** 最近一次 list() 扫描中失败的来源 */
  async scanIssues(): Promise<SessionScanIssue[]> {
    return await unwrap(commands.getSessionScanIssues());
  },

  async getMessages(
    providerId: string,
    sourcePath: string,
    mask = false,
  ): Promise<SessionMessage[]> {
    return await unwrap(
      commands.getSessionMessages(providerId, sourcePath, mask),
    );
  },

  /** 分页读取消息（SESS-04）：超大会话先显示第一页 */
  async getMessagesPage(
    providerId: string,
    sourcePath: string,
    offset: number,
    limit: number,
    mask = false,
  ): Promise<SessionMessagesPage> {
    return await unwrap(
      commands.getSessionMessagesPage(
        providerId,
        sourcePath,
        offset,
        limit,
        mask,
      ),
    );
  },

  /** 取被截断消息的完整内容（SESS-04） */
  async getFullMessage(
    providerId: string,
    sourcePath: string,
    index: number,
    mask = false,
  ): Promise<string> {
    return await unwrap(
      commands.getSessionMessageFull(providerId, sourcePath, index, mask),
    );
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
    return await unwrap(
      commands.exportSession(
        options.providerId,
        options.sourcePath,
        options.format,
        options.mask ?? true,
        options.title ?? null,
        options.filePath ?? null,
      ),
    );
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
    return await unwrap(
      commands.exportSessions(
        options.items.map((item) => ({ ...item, title: item.title ?? null })),
        options.format,
        options.mask ?? true,
        options.filePath,
      ),
    );
  },

  /** 各来源会话的磁盘占用（FEAT-04） */
  async diskUsage(): Promise<SessionDiskUsage[]> {
    return await unwrap(commands.getSessionDiskUsage());
  },

  /** 会话置顶 / 标签（FEAT-04，仅存于 CC Switch 数据库） */
  async listAnnotations(): Promise<SessionAnnotation[]> {
    return await unwrap(commands.listSessionAnnotations());
  },

  async setAnnotation(input: {
    providerId: string;
    sourcePath: string;
    pinned: boolean;
    tags: string[];
  }): Promise<SessionAnnotation | null> {
    return await unwrap(
      commands.setSessionAnnotation(
        input.providerId,
        input.sourcePath,
        input.pinned,
        input.tags,
      ),
    );
  },

  async delete(options: DeleteSessionOptions): Promise<boolean> {
    const { providerId, sessionId, sourcePath } = options;
    return await unwrap(
      commands.deleteSession(providerId, sessionId, sourcePath),
    );
  },

  async deleteMany(
    items: DeleteSessionOptions[],
  ): Promise<DeleteSessionResult[]> {
    return await unwrap(commands.deleteSessions(items));
  },

  async launchTerminal(options: {
    command: string;
    cwd?: string | null;
    customConfig?: string | null;
  }): Promise<boolean> {
    const { command, cwd, customConfig } = options;
    return await unwrap(
      commands.launchSessionTerminal(
        command,
        cwd ?? null,
        customConfig ?? null,
      ),
    );
  },
};
