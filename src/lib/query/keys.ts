/**
 * Central TanStack Query key factory (REF-18).
 *
 * Keys are identical to the literals they replace, so invalidation semantics
 * are unchanged; the factory just makes every producer and invalidator share
 * one definition (a typo in one place used to silently break invalidation).
 */
export const queryKeys = {
  settings: ["settings"] as const,
  profiles: ["profiles"] as const,
  sessions: ["sessions"] as const,
  /** UX-07: backend full-text search over session messages. */
  sessionContentSearch: (query: string) =>
    ["sessions", "contentSearch", query] as const,
  providers: {
    all: ["providers"] as const,
    byApp: (app: string | undefined) => ["providers", app] as const,
  },
  opencodeLiveProviderIds: ["opencodeLiveProviderIds"] as const,
  mcp: {
    all: ["mcp", "all"] as const,
  },
  skills: {
    all: ["skills"] as const,
    repos: ["skills", "repos"] as const,
    installed: ["skills", "installed"] as const,
    discoverable: ["skills", "discoverable"] as const,
    backups: ["skills", "backups"] as const,
    unmanaged: ["skills", "unmanaged"] as const,
    updates: ["skills", "updates"] as const,
  },
  proxy: {
    status: ["proxyStatus"] as const,
    takeoverStatus: ["proxyTakeoverStatus"] as const,
    config: ["proxyConfig"] as const,
    running: ["proxyRunning"] as const,
    liveTakeoverActive: ["liveTakeoverActive"] as const,
    circuitBreakerConfig: ["circuitBreakerConfig"] as const,
    accessToken: ["proxy", "accessToken"] as const,
    lanClientsEnabled: ["proxy", "lanClientsEnabled"] as const,
    clientTokens: ["proxy", "clientTokens"] as const,
    lanTls: ["proxy", "lanTls"] as const,
  },
  /** REF-27: prompts are react-query data like everything else. */
  prompts: {
    all: ["prompts"] as const,
    byApp: (appId: string) => ["prompts", appId] as const,
  },
  claudeDesktopStatus: ["claudeDesktopStatus"] as const,
  claudeDesktopDefaultRoutes: ["claudeDesktopDefaultRoutes"] as const,
  modelsDevPricing: ["models-dev-pricing"] as const,
  healthCheck: ["healthCheck"] as const,
  syncEncryptionEnabled: ["settings", "syncEncryptionEnabled"] as const,
  providerSecretsVault: ["settings", "providerSecretsVault"] as const,
  /** UX-04 (under providerSecretsVault, so toggling refreshes it too). */
  secretVaultStatus: ["settings", "providerSecretsVault", "status"] as const,
  backupSecretReferences: (filename: string | null) =>
    ["settings", "providerSecretsVault", "backup", filename] as const,
  lightweightMode: ["lightweightMode"] as const,
  dbBackups: ["db-backups"] as const,
  sessionMessages: (
    providerId: string | undefined,
    sourcePath: string | undefined,
  ) => ["sessionMessages", providerId, sourcePath] as const,
  skillsSh: (query: string, limit: number, offset: number) =>
    ["skills", "skillssh", query, limit, offset] as const,
  globalProxy: {
    url: ["globalProxyUrl"] as const,
    upstreamStatus: ["upstreamProxyStatus"] as const,
    config: ["globalProxyConfig"] as const,
  },
  appProxyConfig: (appType: string | undefined) =>
    ["appProxyConfig", appType] as const,
  managedAuthStatus: (authProvider: string) =>
    ["managed-auth-status", authProvider] as const,
  subscription: {
    all: ["subscription"] as const,
    quota: (appId: string) => ["subscription", "quota", appId] as const,
  },
  quota: {
    codexOauth: (accountId: string | null | undefined) =>
      ["codex_oauth", "quota", accountId ?? "default"] as const,
    copilot: (accountId: string | null | undefined) =>
      ["copilot", "quota", accountId ?? "default"] as const,
  },
  omo: {
    currentProviderId: ["omo", "current-provider-id"] as const,
    providerCount: ["omo", "provider-count"] as const,
  },
  omoSlim: {
    currentProviderId: ["omo-slim", "current-provider-id"] as const,
    providerCount: ["omo-slim", "provider-count"] as const,
  },
  failover: {
    providerHealthAll: ["providerHealth"] as const,
    /** PERF-11: batched per-app health (under providerHealthAll). */
    appHealth: (appType: string) => ["providerHealth", "app", appType] as const,
    providerHealth: (
      providerId: string | undefined,
      appType: string | undefined,
    ) => ["providerHealth", providerId, appType] as const,
    circuitBreakerStatsAll: ["circuitBreakerStats"] as const,
    circuitBreakerStats: (
      providerId: string | undefined,
      appType: string | undefined,
    ) => ["circuitBreakerStats", providerId, appType] as const,
    queue: (appType: string | undefined) => ["failoverQueue", appType] as const,
    availableProviders: (appType: string | undefined) =>
      ["availableProvidersForFailover", appType] as const,
    autoEnabled: (appType: string | undefined) =>
      ["autoFailoverEnabled", appType] as const,
  },
} as const;
