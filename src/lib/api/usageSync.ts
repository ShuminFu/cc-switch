import { commands as syncRemoteCommands } from "./bindings/sync_remote";
import { unwrap } from "@/lib/api/invoke";

/** 由 Rust 生成（SYNC-F4） */
export type CrossDeviceUsage =
  import("./bindings/sync_remote").CrossDeviceUsage;

/** Cross-device usage totals shared through cloud sync (SYNC-F4) */
export const usageSyncApi = {
  /** This device's live totals plus the last downloaded totals of other devices */
  async getCrossDeviceUsage(days: number): Promise<CrossDeviceUsage> {
    return await unwrap(syncRemoteCommands.getCrossDeviceUsage(days));
  },

  /** Download only the shared usage totals from the enabled sync backend */
  async syncRefreshRemoteUsage(): Promise<boolean> {
    return await unwrap(syncRemoteCommands.syncRefreshRemoteUsage());
  },
};
