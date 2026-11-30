import { invoke } from "@/lib/tauri";

export type ActivityKind =
  | "failover_switched"
  | "breaker_opened"
  | "limit_reached"
  | "sync_done"
  | "sync_failed"
  | "migration_done"
  | "import_done"
  | "budget_threshold"
  | "webhook_failed"
  | "usage_digest"
  | "usage_anomaly"
  | "hook_failed"
  | "sync_remote_applied"
  | "key_rotated"
  | "apply_rolled_back"
  | "skill_updates_available";

export interface ActivityEvent {
  id: number;
  kind: ActivityKind | string;
  app: string | null;
  payload: Record<string, unknown> | null;
  /** Unix milliseconds. */
  createdAt: number;
  read: boolean;
}

export const activityApi = {
  list: (limit = 100) => invoke<ActivityEvent[]>("list_activity", { limit }),
  unreadCount: () => invoke<number>("get_unread_activity_count"),
  markAllRead: () => invoke<number>("mark_all_activity_read"),
  clear: () => invoke<number>("clear_activity"),
};
