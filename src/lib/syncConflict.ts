import type {
  SyncConflictInfo,
  SyncTransport,
} from "@/lib/api/bindings/sync_remote";

export type { SyncConflictInfo, SyncTransport };

/** Window event that asks the global conflict host to open (SYNC-F1). */
export const OPEN_SYNC_CONFLICT_EVENT = "cc-switch:open-sync-conflict";

export interface OpenSyncConflictDetail {
  transport: SyncTransport;
  /** Already fetched info; the host fetches it when omitted. */
  info?: SyncConflictInfo;
}

export function openSyncConflict(detail: OpenSyncConflictDetail): void {
  window.dispatchEvent(
    new CustomEvent<OpenSyncConflictDetail>(OPEN_SYNC_CONFLICT_EVENT, {
      detail,
    }),
  );
}
