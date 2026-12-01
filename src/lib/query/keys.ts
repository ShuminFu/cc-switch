/**
 * Central TanStack Query key factory (CCS-121).
 *
 * Every query key used by the app must come from here so that invalidation
 * stays consistent. Prefix keys (e.g. `queryKeys.providers.all`) match every
 * key underneath them when passed to `invalidateQueries`.
 *
 * Raw array literals as query keys are rejected by ESLint.
 */
import type { QueryClient } from "@tanstack/react-query";

export const queryKeys = {
  settings: ["settings"] as const,
  secretStorageBackend: ["secretStorageBackend"] as const,
  providerKeyStorage: ["providerKeyStorage"] as const,
  syncEncryptionStatus: ["syncEncryptionStatus"] as const,
  remoteSnapshots: (target: string) => ["remoteSnapshots", target] as const,
  profiles: ["profiles"] as const,
  dbBackups: ["db-backups"] as const,
  modelsDevPricing: ["models-dev-pricing"] as const,

  providers: {
    all: ["providers"] as const,
    list: (appId: string) => ["providers", appId] as const,
  },
  switchPreview: (appId: string, providerId: string, reveal = false) =>
    ["switchPreview", appId, providerId, reveal] as const,
  /** Dry run of any writer (CCS-1303); `op` is the PreviewOp. */
  operationPreview: (op: unknown, reveal = false) =>
    ["operationPreview", op, reveal] as const,
  switchHistory: {
    all: ["switchHistory"] as const,
    list: (appId: string) => ["switchHistory", "list", appId] as const,
    diff: (id: string, reveal = false) =>
      ["switchHistory", "diff", id, reveal] as const,
  },
  projectBindings: ["projectBindings"] as const,
  /** The one trust store for bundle and pack signing keys (CCS-1204). */
  trustedKeys: ["trustedKeys"] as const,
  /** Provider keys the keychain cannot resolve (CCS-1318). */
  unresolvedKeyRefs: ["unresolvedKeyRefs"] as const,
  teamBundles: {
    signingKey: ["teamBundles", "signingKey"] as const,
    prompts: (appId: string) => ["teamBundles", "prompts", appId] as const,
  },
  opencodeLiveProviderIds: ["opencodeLiveProviderIds"] as const,
  claudeDesktopStatus: ["claudeDesktopStatus"] as const,
  claudeDesktopDefaultRoutes: ["claudeDesktopDefaultRoutes"] as const,

  usage: (providerId: string, appId: string) =>
    ["usage", providerId, appId] as const,
  subscription: {
    quota: (appId: string) => ["subscription", "quota", appId] as const,
  },
  copilot: {
    quota: (accountId: string) => ["copilot", "quota", accountId] as const,
  },
  codexOauth: {
    quota: (accountId: string) => ["codex_oauth", "quota", accountId] as const,
  },

  managedAuthStatus: (authProvider: string) =>
    ["managed-auth-status", authProvider] as const,

  mcp: {
    all: ["mcp", "all"] as const,
    health: ["mcp", "health"] as const,
  },

  skills: {
    all: ["skills"] as const,
    installed: ["skills", "installed"] as const,
    backups: ["skills", "backups"] as const,
    discoverable: ["skills", "discoverable"] as const,
    unmanaged: ["skills", "unmanaged"] as const,
    repos: ["skills", "repos"] as const,
    updates: ["skills", "updates"] as const,
    skillssh: (query: string, limit: number, offset: number) =>
      ["skills", "skillssh", query, limit, offset] as const,
  },

  /** Managed / enterprise settings overview per app (CCS-719). */
  managedSettings: (app: string) => ["managedSettings", app] as const,
  /** Scheduled / remote backup status (CCS-721). */
  backupScheduleStatus: ["backupScheduleStatus"] as const,
  /** Session trash (CCS-722). */
  sessionTrash: ["sessionTrash"] as const,
  /** Signed preset / usage-script packs (CCS-735). */
  packs: {
    all: ["packs"] as const,
    installed: ["packs", "installed"] as const,
    outdatedScripts: ["packs", "outdatedScripts"] as const,
    presets: ["packs", "presets"] as const,
    preview: (url: string) => ["packs", "preview", url] as const,
  },

  sessions: ["sessions"] as const,
  sessionMessages: (providerId: string | undefined, sourcePath?: string) =>
    ["sessionMessages", providerId, sourcePath] as const,
  /** Paged transcript; prefixed by sessionMessages so removals cover both. */
  sessionMessagePages: (providerId: string | undefined, sourcePath?: string) =>
    ["sessionMessages", providerId, sourcePath, "pages"] as const,
  sessionScanStatus: (scanAt: number) => ["sessionScanStatus", scanAt] as const,
  sessionSearch: (query: string, providerFilter: string, scanAt: number) =>
    ["sessionSearch", query, providerFilter, scanAt] as const,
  sessionManagerSettings: ["sessionManagerSettings"] as const,

  /** Running app version (local, never changes during a session). */
  appVersion: ["appVersion"] as const,
  /** Installed / latest version of one CLI tool (CCS-613). */
  toolVersion: (name: string) => ["toolVersion", name] as const,

  /** First-run wizard (CCS-730). */
  onboarding: {
    tools: ["onboarding", "tools"] as const,
  },

  /** Global search sources (CCS-726); refetched when the palette opens. */
  globalSearch: {
    providers: (appId: string) => ["globalSearch", "providers", appId] as const,
    prompts: (appId: string) => ["globalSearch", "prompts", appId] as const,
    sessionHits: (query: string) =>
      ["globalSearch", "sessionHits", query] as const,
  },

  omo: {
    currentProviderId: ["omo", "current-provider-id"] as const,
    providerCount: ["omo", "provider-count"] as const,
  },
  omoSlim: {
    currentProviderId: ["omo-slim", "current-provider-id"] as const,
    providerCount: ["omo-slim", "provider-count"] as const,
  },

  proxy: {
    status: ["proxyStatus"] as const,
    takeoverStatus: ["proxyTakeoverStatus"] as const,
    running: ["proxyRunning"] as const,
    liveTakeoverActive: ["liveTakeoverActive"] as const,
    config: ["proxyConfig"] as const,
    globalConfig: ["globalProxyConfig"] as const,
    appConfig: (appType: string) => ["appProxyConfig", appType] as const,
    globalUrl: ["globalProxyUrl"] as const,
    upstreamStatus: ["upstreamProxyStatus"] as const,
    metrics: ["proxyMetrics"] as const,
    inspectorEnabled: ["requestInspectorEnabled"] as const,
    inspectedRequests: ["inspectedRequests"] as const,
    inspectedRequest: (traceId: string) =>
      ["inspectedRequests", traceId] as const,
    inboundKeys: ["inboundKeys"] as const,
  },

  /** Routing policy state (CCS-701…714). */
  routing: {
    all: ["routing"] as const,
    cooldowns: (appType: string) => ["routing", "cooldowns", appType] as const,
    journal: (appType: string) => ["routing", "journal", appType] as const,
    policy: ["routing", "policy"] as const,
    budget: (appType: string) => ["routing", "budget", appType] as const,
    rateLimits: (appType: string) =>
      ["routing", "rateLimits", appType] as const,
    limits: (appType: string) => ["routing", "limits", appType] as const,
    shadow: (appType: string) => ["routing", "shadow", appType] as const,
  },

  failover: {
    queue: (appType: string) => ["failoverQueue", appType] as const,
    availableProviders: (appType: string) =>
      ["availableProvidersForFailover", appType] as const,
    autoEnabled: (appType: string) => ["autoFailoverEnabled", appType] as const,
  },

  providerHealth: {
    all: ["providerHealth"] as const,
    detail: (providerId: string, appType: string) =>
      ["providerHealth", providerId, appType] as const,
    /** All providers of one app (batched, CCS-527). */
    list: (appType: string) => ["providerHealth", "list", appType] as const,
    /** Every provider of every app with 24 h statistics (CCS-728). */
    dashboard: ["providerHealth", "dashboard"] as const,
  },
  /** Tray / mini switcher provider lists (CCS-729). */
  quickSwitch: {
    entries: ["quickSwitch", "entries"] as const,
  },
  circuitBreaker: {
    config: ["circuitBreakerConfig"] as const,
    statsAll: ["circuitBreakerStats"] as const,
    stats: (providerId: string, appType: string) =>
      ["circuitBreakerStats", providerId, appType] as const,
  },
} as const;

/**
 * Invalidate everything that depends on the provider list of one app:
 * the provider list itself and the failover queue / candidate lists
 * (which otherwise go stale after add/delete).
 */
export async function invalidateProviderScope(
  queryClient: QueryClient,
  appId: string,
): Promise<void> {
  await Promise.all([
    queryClient.invalidateQueries({
      queryKey: queryKeys.providers.list(appId),
    }),
    queryClient.invalidateQueries({
      queryKey: queryKeys.failover.queue(appId),
    }),
    queryClient.invalidateQueries({
      queryKey: queryKeys.failover.availableProviders(appId),
    }),
  ]);
}
