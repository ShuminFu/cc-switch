import { extractErrorMessage } from "@/utils/errorUtils";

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
