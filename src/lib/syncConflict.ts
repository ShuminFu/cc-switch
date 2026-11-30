import { extractErrorCode, extractErrorMessage } from "@/utils/errorUtils";

/** Marker the backend puts in sync errors caused by a remote conflict (CCS-302). */
export const SYNC_CONFLICT_MARKER = "[SYNC_CONFLICT]";

/** Error source recorded in sync status while auto-sync is paused by a conflict. */
export const SYNC_CONFLICT_ERROR_SOURCE = "conflict";

export function isSyncConflictError(error: unknown): boolean {
  return extractErrorMessage(error).includes(SYNC_CONFLICT_MARKER);
}

/** The backend's conflict message without the machine-readable marker. */
export function stripSyncConflictMarker(
  message: string | null | undefined,
): string {
  return (message ?? "").replace(SYNC_CONFLICT_MARKER, "").trim();
}

/**
 * Backend error codes that can only be resolved by an explicit "re-initialise
 * remote" (CCS-403/CCS-404): the local passphrase does not unlock the remote,
 * or the remote is plaintext while a passphrase is set on this device.
 */
export const SYNC_REINIT_ERROR_CODES = [
  "sync.passphrase_mismatch",
  "sync.remote_unencrypted",
] as const;

export type SyncReinitReason = (typeof SYNC_REINIT_ERROR_CODES)[number];

/** The re-initialise reason carried by `error`, if any. */
export function syncReinitReason(error: unknown): SyncReinitReason | null {
  const code = extractErrorCode(error);
  return code !== undefined &&
    (SYNC_REINIT_ERROR_CODES as readonly string[]).includes(code)
    ? (code as SyncReinitReason)
    : null;
}
