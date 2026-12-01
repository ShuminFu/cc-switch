import { commands } from "@/types/generated/commands";
import type { ActivityEvent } from "@/types/generated/ActivityEvent";
export type { ActivityEvent };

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
  | "skill_updates_available"
  | "secret_detected"
  | "team_bundle_update"
  | "team_bundle_invalid"
  | "remote_action";

export const activityApi = {
  list: (limit = 100) => commands.listActivity({ limit }),
  unreadCount: () => commands.getUnreadActivityCount(),
  markAllRead: () => commands.markAllActivityRead(),
  clear: () => commands.clearActivity(),
};
