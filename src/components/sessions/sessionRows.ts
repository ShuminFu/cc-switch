import type { SessionMeta } from "@/types";
import {
  getSessionKey,
  type SessionDirectoryGroup,
  type SessionProviderGroup,
} from "./utils";

/**
 * AX-04: the session list as flat rows (group headers and sessions), so
 * it can be virtualized like any list.
 */
export type SessionRow =
  | { kind: "provider"; key: string; group: SessionProviderGroup }
  | {
      kind: "directory";
      key: string;
      group: SessionDirectoryGroup;
    }
  | { kind: "session"; key: string; session: SessionMeta; depth: 0 | 1 | 2 };

/** Lists longer than this are virtualized. */
export const VIRTUALIZE_AFTER = 60;

export function flattenSessions(
  mode: "flat" | "grouped",
  sessions: SessionMeta[],
  groups: SessionProviderGroup[],
  expandedProviders: Set<string>,
  expandedDirectories: Set<string>,
): SessionRow[] {
  if (mode !== "grouped") {
    return sessions.map((session) => ({
      kind: "session",
      key: getSessionKey(session),
      session,
      depth: 0,
    }));
  }
  const rows: SessionRow[] = [];
  for (const group of groups) {
    rows.push({ kind: "provider", key: `p:${group.providerId}`, group });
    if (!expandedProviders.has(group.providerId)) continue;
    for (const directory of group.directories) {
      rows.push({
        kind: "directory",
        key: `d:${directory.key}`,
        group: directory,
      });
      if (!expandedDirectories.has(directory.key)) continue;
      for (const session of directory.sessions) {
        rows.push({
          kind: "session",
          key: getSessionKey(session),
          session,
          depth: 2,
        });
      }
    }
  }
  return rows;
}

/** Height estimates before rows are measured (px, including the gap). */
export function estimateRowSize(row: SessionRow | undefined): number {
  if (!row) return 64;
  return row.kind === "session" ? 68 : 40;
}
