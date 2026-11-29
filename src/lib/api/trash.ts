import { invoke } from "@/lib/tauri";

export type TrashKind = "provider" | "mcp";

export interface TrashItem {
  id: string;
  kind: TrashKind;
  /** App id for providers; null for MCP servers. */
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
};
