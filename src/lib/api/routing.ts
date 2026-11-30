import { typedInvoke } from "./commands";
import type { CooldownView, RoutingJournalEntry } from "@/types/routing";

/** Routing policy IPC (mirrors src-tauri/src/commands/routing.rs). */
export const routingApi = {
  /** Active cooldowns of an app's providers (empty while the proxy is off). */
  async getCooldowns(appType: string): Promise<CooldownView[]> {
    return typedInvoke("get_provider_cooldowns", { appType });
  },

  async clearCooldown(appType: string, providerId: string): Promise<void> {
    await typedInvoke("clear_provider_cooldown", { appType, providerId });
  },

  /** Recent routing decisions, newest first. */
  async getJournal(
    appType?: string,
    limit = 20,
  ): Promise<RoutingJournalEntry[]> {
    return typedInvoke("get_routing_journal", {
      appType: appType ?? null,
      traceId: null,
      limit,
    });
  },
};
