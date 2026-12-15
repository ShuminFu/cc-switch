/**
 * Central TanStack Query key registry.
 *
 * Every query key used by the app is produced by a factory in this file, so a
 * renamed key or a new app only has to be changed here. Invalidating a key
 * that no query registers is a silent no-op in TanStack Query, which is why
 * call sites must never hand-write key arrays.
 *
 * `QUERY_KEY_ROOTS` lists the first segment of every key the factories below
 * can produce; `tests/lib/queryKeys.test.ts` asserts that helpers only emit
 * registered roots.
 */
import type { QueryClient } from "@tanstack/react-query";
import type { AppId } from "@/lib/api/types";
import type { HermesMemoryKind } from "@/types";
import type { UsageRangeSelection, UsageScopeFilters } from "@/types/usage";

// ── Providers ─────────────────────────────────────────────────

export const providerKeys = {
  all: ["providers"] as const,
  // Accepts plain strings: proxy/failover hooks pass backend app-type strings.
  list: (appId: AppId | string | undefined) => ["providers", appId] as const,
};

export const opencodeKeys = {
  liveProviderIds: ["opencodeLiveProviderIds"] as const,
};

/**
 * Centralized query keys for all OpenClaw-related queries.
 */
export const openclawKeys = {
  all: ["openclaw"] as const,
  liveProviderIds: ["openclaw", "liveProviderIds"] as const,
  defaultModel: ["openclaw", "defaultModel"] as const,
  env: ["openclaw", "env"] as const,
  tools: ["openclaw", "tools"] as const,
  agentsDefaults: ["openclaw", "agentsDefaults"] as const,
  health: ["openclaw", "health"] as const,
};

/**
 * Centralized query keys for all Hermes-related queries.
 */
export const hermesKeys = {
  all: ["hermes"] as const,
  liveProviderIds: ["hermes", "liveProviderIds"] as const,
  modelConfig: ["hermes", "modelConfig"] as const,
  memory: (kind: HermesMemoryKind) => ["hermes", "memory", kind] as const,
  memoryLimits: ["hermes", "memoryLimits"] as const,
};

function createOmoQueryKeys<P extends "omo" | "omo-slim">(prefix: P) {
  return {
    all: [prefix] as const,
    currentProviderId: () => [prefix, "current-provider-id"] as const,
  };
}

export const omoKeys = createOmoQueryKeys("omo");
export const omoSlimKeys = createOmoQueryKeys("omo-slim");

/** Apps whose providers are written additively into the live config. */
export type LiveProviderIdsAppId = "opencode" | "openclaw" | "hermes";

/** Cache key of the "which providers are in the live config" query. */
export function liveProviderIdsKey(appId: LiveProviderIdsAppId) {
  switch (appId) {
    case "opencode":
      return opencodeKeys.liveProviderIds;
    case "openclaw":
      return openclawKeys.liveProviderIds;
    case "hermes":
      return hermesKeys.liveProviderIds;
  }
}

export const claudeDesktopKeys = {
  status: ["claudeDesktopStatus"] as const,
  defaultRoutes: ["claudeDesktopDefaultRoutes"] as const,
};

export const managedAuthKeys = {
  status: (authProvider: string) =>
    ["managed-auth-status", authProvider] as const,
};

// ── Settings / profiles / backups ─────────────────────────────

export const settingsKeys = {
  all: ["settings"] as const,
  loadFailure: ["settings", "loadFailure"] as const,
  rectifier: ["settings", "rectifier"] as const,
  optimizer: ["settings", "optimizer"] as const,
  logConfig: ["settings", "logConfig"] as const,
  appConfigDirInfo: ["settings", "appConfigDirInfo"] as const,
};

export const profileKeys = {
  all: ["profiles"] as const,
};

export const backupKeys = {
  db: ["db-backups"] as const,
};

// ── MCP / skills / sessions ───────────────────────────────────

export const mcpKeys = {
  all: ["mcp"] as const,
  list: ["mcp", "all"] as const,
  /** Backend-parsed preview of an MCP deep link (keyed by the full request). */
  deeplinkPreview: (request: unknown) =>
    ["mcp", "deeplink-preview", request] as const,
};

export const skillKeys = {
  all: ["skills"] as const,
  installed: ["skills", "installed"] as const,
  backups: ["skills", "backups"] as const,
  discoverable: ["skills", "discoverable"] as const,
  unmanaged: ["skills", "unmanaged"] as const,
  repos: ["skills", "repos"] as const,
  updates: ["skills", "updates"] as const,
  skillsSh: (query: string, limit: number) =>
    ["skills", "skillssh", query, limit] as const,
};

export const sessionKeys = {
  all: ["sessions"] as const,
  messagesAll: ["sessionMessages"] as const,
  messages: (providerId: string | undefined, sourcePath: string | undefined) =>
    ["sessionMessages", providerId, sourcePath] as const,
};

// ── Proxy / failover ──────────────────────────────────────────

export const proxyKeys = {
  status: ["proxyStatus"] as const,
  running: ["proxyRunning"] as const,
  liveTakeoverActive: ["liveTakeoverActive"] as const,
  takeoverStatus: ["proxyTakeoverStatus"] as const,
  config: ["proxyConfig"] as const,
  globalConfig: ["globalProxyConfig"] as const,
  appConfig: (appType: string) => ["appProxyConfig", appType] as const,
  globalProxyUrl: ["globalProxyUrl"] as const,
  upstreamStatus: ["upstreamProxyStatus"] as const,
};

export const failoverKeys = {
  providerHealthAll: ["providerHealth"] as const,
  providerHealth: (providerId: string, appType: string) =>
    ["providerHealth", providerId, appType] as const,
  circuitBreakerConfig: ["circuitBreakerConfig"] as const,
  circuitBreakerStatsAll: ["circuitBreakerStats"] as const,
  circuitBreakerStats: (providerId: string, appType: string) =>
    ["circuitBreakerStats", providerId, appType] as const,
  queue: (appType: string) => ["failoverQueue", appType] as const,
  availableProviders: (appType: string) =>
    ["availableProvidersForFailover", appType] as const,
  autoFailoverEnabled: (appType: string) =>
    ["autoFailoverEnabled", appType] as const,
};

// ── Usage / subscriptions ─────────────────────────────────────

export type RequestLogsKey = {
  preset: UsageRangeSelection["preset"];
  customStartDate?: number;
  customEndDate?: number;
  liveEndTime?: boolean;
  appType?: string;
  providerName?: string;
  model?: string;
  statusCode?: number;
};

export const usageKeys = {
  all: ["usage"] as const,
  summary: (
    preset: UsageRangeSelection["preset"],
    customStartDate: number | undefined,
    customEndDate: number | undefined,
    filters?: UsageScopeFilters,
    liveEndTime?: boolean,
  ) =>
    [
      ...usageKeys.all,
      "summary",
      preset,
      customStartDate ?? 0,
      customEndDate ?? 0,
      liveEndTime ?? false,
      filters?.appType ?? null,
      filters?.providerName ?? null,
      filters?.model ?? null,
    ] as const,
  summaryByApp: (
    preset: UsageRangeSelection["preset"],
    customStartDate: number | undefined,
    customEndDate: number | undefined,
    filters?: Pick<UsageScopeFilters, "providerName" | "model">,
    liveEndTime?: boolean,
  ) =>
    [
      ...usageKeys.all,
      "summary-by-app",
      preset,
      customStartDate ?? 0,
      customEndDate ?? 0,
      liveEndTime ?? false,
      filters?.providerName ?? null,
      filters?.model ?? null,
    ] as const,
  trends: (
    preset: UsageRangeSelection["preset"],
    customStartDate: number | undefined,
    customEndDate: number | undefined,
    filters?: UsageScopeFilters,
    liveEndTime?: boolean,
  ) =>
    [
      ...usageKeys.all,
      "trends",
      preset,
      customStartDate ?? 0,
      customEndDate ?? 0,
      liveEndTime ?? false,
      filters?.appType ?? null,
      filters?.providerName ?? null,
      filters?.model ?? null,
    ] as const,
  providerStats: (
    preset: UsageRangeSelection["preset"],
    customStartDate: number | undefined,
    customEndDate: number | undefined,
    filters?: UsageScopeFilters,
    liveEndTime?: boolean,
  ) =>
    [
      ...usageKeys.all,
      "provider-stats",
      preset,
      customStartDate ?? 0,
      customEndDate ?? 0,
      liveEndTime ?? false,
      filters?.appType ?? null,
      filters?.providerName ?? null,
      filters?.model ?? null,
    ] as const,
  modelStats: (
    preset: UsageRangeSelection["preset"],
    customStartDate: number | undefined,
    customEndDate: number | undefined,
    filters?: UsageScopeFilters,
    liveEndTime?: boolean,
  ) =>
    [
      ...usageKeys.all,
      "model-stats",
      preset,
      customStartDate ?? 0,
      customEndDate ?? 0,
      liveEndTime ?? false,
      filters?.appType ?? null,
      filters?.providerName ?? null,
      filters?.model ?? null,
    ] as const,
  logs: (key: RequestLogsKey, page: number, pageSize: number) =>
    [
      ...usageKeys.all,
      "logs",
      key.preset,
      key.customStartDate ?? 0,
      key.customEndDate ?? 0,
      key.liveEndTime ?? false,
      key.appType ?? "",
      key.providerName ?? "",
      key.model ?? "",
      key.statusCode ?? -1,
      page,
      pageSize,
    ] as const,
  detail: (requestId: string) =>
    [...usageKeys.all, "detail", requestId] as const,
  pricing: () => [...usageKeys.all, "pricing"] as const,
  limits: (providerId: string, appType: string) =>
    [...usageKeys.all, "limits", providerId, appType] as const,
  dataSources: () => [...usageKeys.all, "data-sources"] as const,
  credentials: (appType: string, providerId: string, settingsConfig: unknown) =>
    [
      ...usageKeys.all,
      "credentials",
      appType,
      providerId,
      JSON.stringify(settingsConfig ?? null),
    ] as const,
};

/**
 * Provider usage-script results. Their own root keeps dashboard-wide
 * `usageKeys.all` invalidations from re-running every provider's script
 * (external balance requests) when the providers view comes back (CCS-292).
 */
export const usageScriptKeys = {
  all: ["usageScript"] as const,
  byProvider: (providerId: string, appId: string) =>
    [...usageScriptKeys.all, providerId, appId] as const,
};

export const modelsDevKeys = {
  pricing: ["models-dev-pricing"] as const,
};

export const subscriptionKeys = {
  all: ["subscription"] as const,
  quota: (appId: AppId) => [...subscriptionKeys.all, "quota", appId] as const,
};

export const copilotKeys = {
  quota: (accountId: string | null) =>
    ["copilot", "quota", accountId ?? "default"] as const,
};

export const codexOauthKeys = {
  quota: (accountId: string | null) =>
    ["codex_oauth", "quota", accountId ?? "default"] as const,
};

// ── Root registry ─────────────────────────────────────────────

/** First segment of every key the factories above can produce. */
export const QUERY_KEY_ROOTS = [
  "providers",
  "opencodeLiveProviderIds",
  "openclaw",
  "hermes",
  "omo",
  "omo-slim",
  "claudeDesktopStatus",
  "claudeDesktopDefaultRoutes",
  "managed-auth-status",
  "settings",
  "profiles",
  "db-backups",
  "mcp",
  "skills",
  "sessions",
  "sessionMessages",
  "proxyStatus",
  "proxyRunning",
  "liveTakeoverActive",
  "proxyTakeoverStatus",
  "proxyConfig",
  "globalProxyConfig",
  "appProxyConfig",
  "globalProxyUrl",
  "upstreamProxyStatus",
  "providerHealth",
  "circuitBreakerConfig",
  "circuitBreakerStats",
  "failoverQueue",
  "availableProvidersForFailover",
  "autoFailoverEnabled",
  "usage",
  "usageScript",
  "models-dev-pricing",
  "subscription",
  "copilot",
  "codex_oauth",
] as const;

export type QueryKeyRoot = (typeof QUERY_KEY_ROOTS)[number];

// ── Shared invalidation helpers ───────────────────────────────

/**
 * Keys to refresh after a provider of `appId` was added, updated, deleted,
 * switched or removed from the live config. One list for every mutation so
 * the chains cannot drift apart.
 */
export function providerChangeKeys(
  appId: AppId,
): ReadonlyArray<readonly unknown[]> {
  const keys: Array<readonly unknown[]> = [providerKeys.list(appId)];
  switch (appId) {
    case "claude-desktop":
      keys.push(proxyKeys.status, claudeDesktopKeys.status);
      break;
    case "opencode":
      keys.push(
        opencodeKeys.liveProviderIds,
        omoKeys.currentProviderId(),
        omoSlimKeys.currentProviderId(),
      );
      break;
    case "openclaw":
      keys.push(
        openclawKeys.liveProviderIds,
        openclawKeys.defaultModel,
        openclawKeys.health,
      );
      break;
    case "hermes":
      keys.push(hermesKeys.liveProviderIds, hermesKeys.modelConfig);
      break;
    default:
      break;
  }
  return keys;
}

export async function invalidateAfterProviderChange(
  queryClient: QueryClient,
  appId: AppId,
): Promise<void> {
  await Promise.all(
    providerChangeKeys(appId).map((queryKey) =>
      queryClient.invalidateQueries({ queryKey }),
    ),
  );
}

/** Keys holding proxy runtime/takeover state. */
export function proxyStateKeys(): ReadonlyArray<readonly unknown[]> {
  return [
    proxyKeys.status,
    proxyKeys.running,
    proxyKeys.liveTakeoverActive,
    proxyKeys.takeoverStatus,
  ];
}

export async function invalidateProxyState(
  queryClient: QueryClient,
): Promise<void> {
  await Promise.all(
    proxyStateKeys().map((queryKey) =>
      queryClient.invalidateQueries({ queryKey }),
    ),
  );
}

export function invalidateSettings(queryClient: QueryClient): Promise<void> {
  return queryClient.invalidateQueries({ queryKey: settingsKeys.all });
}
