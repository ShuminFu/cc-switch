import { commands } from "@/types/generated/commands";
import type { TrashItem } from "@/types/generated/TrashItem";
export type { TrashItem };

export type TrashKind =
  | "provider"
  | "mcp"
  | "prompt"
  | "skill"
  | "profile"
  | "universalProvider"
  | "session";

export const trashApi = {
  list: () => commands.listTrash(),
  restore: (id: string) => commands.restoreTrashItem({ id }),
  remove: (id: string) => commands.deleteTrashItem({ id }),
  empty: () => commands.emptyTrash(),
  /**
   * UX-15: restore the newest trash entry for a deleted item. Returns false
   * when the trash holds no snapshot of it.
   */
  restoreLatest: async (
    kind: TrashKind,
    itemId: string,
    app?: string | null,
  ): Promise<boolean> => {
    const items = await commands.listTrash();
    // The list is newest first.
    const entry = items.find(
      (item) =>
        item.kind === kind &&
        item.itemId === itemId &&
        (app === undefined || item.app === app),
    );
    if (!entry) return false;
    await commands.restoreTrashItem({ id: entry.id });
    return true;
  },
};
