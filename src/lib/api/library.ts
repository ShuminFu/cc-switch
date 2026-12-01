import { commands } from "@/types/generated/commands";
import type { LibraryEntry } from "@/types/generated/LibraryEntry";
import type { LibraryImportResult } from "@/types/generated/LibraryImportResult";
import type { LibraryItem } from "@/types/generated/LibraryItem";
import type { LibraryKind } from "@/types/generated/LibraryKind";
import type { LibraryVersion } from "@/types/generated/LibraryVersion";

export type {
  LibraryEntry,
  LibraryImportResult,
  LibraryItem,
  LibraryKind,
  LibraryVersion,
};

/** Apps each library kind can be enabled for (mirrors `LibraryKind::apps`). */
export const LIBRARY_APPS: Record<LibraryKind, string[]> = {
  agent: ["claude", "opencode"],
  command: ["claude", "codex", "gemini"],
};

/** AG-06 / AG-07: subagent and slash-command libraries. */
export const libraryApi = {
  list: async (kind: LibraryKind): Promise<LibraryEntry[]> =>
    (await commands.listLibraryItems({ kind })) ?? [],
  save: (kind: LibraryKind, item: LibraryItem) =>
    commands.saveLibraryItem({ kind, item }),
  remove: (kind: LibraryKind, id: string) =>
    commands.deleteLibraryItem({ kind, id }),
  setEnabled: (kind: LibraryKind, id: string, app: string, enabled: boolean) =>
    commands.setLibraryItemEnabled({ kind, id, app, enabled }),
  importFrom: (kind: LibraryKind, app: string) =>
    commands.importLibraryItems({ kind, app }),
  versions: (kind: LibraryKind, id: string) =>
    commands.listLibraryVersions({ kind, id }),
  restore: (kind: LibraryKind, id: string, versionId: number) =>
    commands.restoreLibraryVersion({ kind, id, versionId }),
  setInProject: (
    kind: LibraryKind,
    id: string,
    app: string,
    projectDir: string,
    enabled: boolean,
  ) => commands.setLibraryItemInProject({ kind, id, app, projectDir, enabled }),
};
