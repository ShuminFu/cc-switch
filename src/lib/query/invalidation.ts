/**
 * Targeted invalidation (CCS-1037). `invalidateQueries()` without a key
 * refetches every provider, usage, quota and health query; it is rejected
 * by ESLint. Use the narrowest key, or `invalidateAfterDataReplace` when the
 * whole local data set was replaced.
 */
import type { QueryClient } from "@tanstack/react-query";
import { queryKeys } from "./keys";

/**
 * Query roots (the first key element) backed by the database or the app
 * settings: a sync download, a remote snapshot restore or a backup restore
 * replaces all of them.
 */
export const DATA_REPLACE_ROOTS: readonly string[] = [
  "settings",
  "secretStorageBackend",
  "providerKeyStorage",
  "syncEncryptionStatus",
  "profiles",
  "providers",
  "switchPreview",
  "operationPreview",
  "switchHistory",
  "projectBindings",
  "teamBundles",
  "opencodeLiveProviderIds",
  "claudeDesktopStatus",
  "claudeDesktopDefaultRoutes",
  "usage",
  "subscription",
  "mcp",
  "skills",
  "managedSettings",
  "backupScheduleStatus",
  "sessionTrash",
  "packs",
  "trustedKeys",
  "unresolvedKeyRefs",
  "sessionManagerSettings",
  "globalSearch",
  "omo",
  "omo-slim",
  "proxyTakeoverStatus",
  "liveTakeoverActive",
  "proxyConfig",
  "globalProxyConfig",
  "appProxyConfig",
  "globalProxyUrl",
  "upstreamProxyStatus",
  "inboundKeys",
  "routing",
  "failoverQueue",
  "availableProvidersForFailover",
  "autoFailoverEnabled",
  "providerHealth",
  "quickSwitch",
  "circuitBreakerConfig",
  "circuitBreakerStats",
];

/**
 * Roots a data replace leaves alone: remote services, files outside the
 * database (sessions, backups), runtime state and versions.
 */
export const NOT_DATA_ROOTS: readonly string[] = [
  "remoteSnapshots",
  "db-backups",
  "models-dev-pricing",
  "copilot",
  "codex_oauth",
  "managed-auth-status",
  "sessions",
  "sessionMessages",
  "sessionScanStatus",
  "sessionSearch",
  "appVersion",
  "toolVersion",
  "onboarding",
  "proxyStatus",
  "proxyRunning",
  "proxyMetrics",
  "requestInspectorEnabled",
  "inspectedRequests",
];

const dataRoots = new Set(DATA_REPLACE_ROOTS);

/** After the local data set was replaced (download / restore). */
export function invalidateAfterDataReplace(
  queryClient: QueryClient,
): Promise<void> {
  return queryClient.invalidateQueries({
    predicate: (query) => dataRoots.has(String(query.queryKey[0])),
  });
}

/** After the sync settings (WebDAV / S3) were saved. */
export function invalidateSyncSettings(
  queryClient: QueryClient,
): Promise<void> {
  return queryClient.invalidateQueries({ queryKey: queryKeys.settings });
}
