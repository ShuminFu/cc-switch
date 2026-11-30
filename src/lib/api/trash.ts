import { invoke } from "@/lib/tauri";

export type TrashKind =
  | "provider"
  | "mcp"
  | "prompt"
  | "skill"
  | "profile"
  | "universalProvider";

export interface TrashItem {
  id: string;
  kind: TrashKind;
  /** App id for providers and prompts; null for the other kinds. */
  app: string | null;
  itemId: string;
  name: string;
  /** Unix seconds. */
  deletedAt: number;
  expiresAt: number;
}

export const trashApi = {
  list: () => invoke<TrashItem[]>("list_trash"),
  restore: (id: string) => invoke<void>("restore_trash_item", { id }),
  remove: (id: string) => invoke<void>("delete_trash_item", { id }),
  empty: () => invoke<number>("empty_trash"),
  /**
   * UX-15: restore the newest trash entry for a deleted item. Returns false
   * when the trash holds no snapshot of it.
   */
  restoreLatest: async (
    kind: TrashKind,
    itemId: string,
    app?: string | null,
  ): Promise<boolean> => {
    const items = await invoke<TrashItem[]>("list_trash");
    // The list is newest first.
    const entry = items.find(
      (item) =>
        item.kind === kind &&
        item.itemId === itemId &&
        (app === undefined || item.app === app),
    );
    if (!entry) return false;
    await invoke<void>("restore_trash_item", { id: entry.id });
    return true;
  },
};
