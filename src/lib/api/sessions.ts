import { commands } from "@/types/generated/commands";
import type { SessionSearchHit } from "@/types/generated/SessionSearchHit";
import type { SessionSearchStatus } from "@/types/generated/SessionSearchStatus";
import type { SessionCost } from "@/types/generated/SessionCost";
import type { SessionAnnotation } from "@/types/generated/SessionAnnotation";
import type { CleanupCandidate } from "@/types/generated/CleanupCandidate";
import type { CleanupFilter } from "@/types/generated/CleanupFilter";
import type { CleanupPlan } from "@/types/generated/CleanupPlan";
import type { CleanupResult } from "@/types/generated/CleanupResult";
import type { CleanupTarget } from "@/types/generated/CleanupTarget";
import type { SessionMessage, SessionMeta } from "@/types";
import type { DeleteSessionOutcome } from "@/types/generated/DeleteSessionOutcome";
export type { DeleteSessionOutcome as DeleteSessionResult };

export type {
  CleanupCandidate,
  CleanupFilter,
  CleanupPlan,
  CleanupResult,
  CleanupTarget,
  SessionAnnotation,
  SessionCost,
  SessionSearchHit,
  SessionSearchStatus,
};

export type SessionExportFormat = "markdown" | "html";

export interface SessionExportOptions {
  providerId: string;
  sessionId: string;
  sourcePath: string;
  title?: string | null;
  projectDir?: string | null;
  format: SessionExportFormat;
  /** Replace credentials with •••• (default in the UI). */
  mask: boolean;
}

export interface DeleteSessionOptions {
  providerId: string;
  sessionId: string;
  sourcePath: string;
}

export const sessionsApi = {
  async list(): Promise<SessionMeta[]> {
    return await commands.listSessions();
  },

  async getMessages(
    providerId: string,
    sourcePath: string,
  ): Promise<SessionMessage[]> {
    return await commands.getSessionMessages({ providerId, sourcePath });
  },

  async delete(options: DeleteSessionOptions): Promise<boolean> {
    const { providerId, sessionId, sourcePath } = options;
    return await commands.deleteSession({
      providerId,
      sessionId,
      sourcePath,
    });
  },

  async deleteMany(
    items: DeleteSessionOptions[],
  ): Promise<DeleteSessionOutcome[]> {
    return await commands.deleteSessions({ items });
  },

  /** UX-11: full-text search across session messages. */
  search: (query: string, limit?: number) =>
    commands.searchSessions(query, limit),
  searchStatus: () => commands.getSessionSearchStatus(),
  setSearchEnabled: (enabled: boolean) =>
    commands.setSessionSearchEnabled(enabled),

  /** UX-13: tokens and cost per session (linked usage rows only). */
  costs: () => commands.getSessionCosts(),

  /**
   * UX-12: export a session to Markdown or self-contained HTML. Returns the
   * written path, or null when the save dialog was cancelled.
   */
  export: (options: SessionExportOptions) =>
    commands.exportSession({ ...options }),

  /** AG-11: pins, notes and tags (keyed by provider + session id). */
  annotations: async (): Promise<SessionAnnotation[]> =>
    (await commands.listSessionAnnotations()) ?? [],
  setAnnotation: (annotation: SessionAnnotation) =>
    commands.setSessionAnnotation({ annotation }),

  /** AG-12: dry run, then move the chosen sessions to the trash. */
  planCleanup: (filter: CleanupFilter) =>
    commands.planSessionCleanup({ filter }),
  runCleanup: (targets: CleanupTarget[]) =>
    commands.runSessionCleanup({ targets }),

  /** AG-09: resume with a chosen provider; the live config is not switched. */
  launchWithProvider: (options: {
    app: string;
    providerId: string;
    command: string;
    cwd?: string | null;
  }) => commands.launchSessionWithProvider({ ...options }),

  async launchTerminal(options: {
    command: string;
    cwd?: string | null;
    customConfig?: string | null;
  }): Promise<boolean> {
    const { command, cwd, customConfig } = options;
    return await commands.launchSessionTerminal({
      command,
      cwd,
      customConfig,
    });
  },
};
