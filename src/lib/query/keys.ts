/**
 * 集中定义的 react-query key（REF-03）。
 *
 * 值与原先散落各处的字面量完全相同（前缀失效语义不变），只是集中到一处，
 * 避免拼写不一致与漏改。新代码请优先使用这里的工厂。
 */
export const queryKeys = {
  settings: ["settings"] as const,
  appVersion: ["appVersion"] as const,
  universalProviders: ["universalProviders"] as const,
  /** 本机 CLI 工具版本探测（每个工具一个缓存项） */
  toolVersion: (tool: string) => ["toolVersion", tool] as const,
  profiles: ["profiles"] as const,
  profileStatus: ["profileStatus"] as const,
  proxyStatus: ["proxyStatus"] as const,
  proxyTakeoverStatus: ["proxyTakeoverStatus"] as const,
  proxyConfig: ["proxyConfig"] as const,
  liveTakeoverActive: ["liveTakeoverActive"] as const,
  circuitBreakerConfig: ["circuitBreakerConfig"] as const,
  claudeDesktopStatus: ["claudeDesktopStatus"] as const,
  mcpAll: ["mcp", "all"] as const,
  sessions: ["sessions"] as const,
  sessionAnnotations: ["sessionAnnotations"] as const,
  skills: ["skills"] as const,
  skillsInstalled: ["skills", "installed"] as const,
  skillsRepos: ["skills", "repos"] as const,
  skillsDiscoverable: ["skills", "discoverable"] as const,
  skillsBackups: ["skills", "backups"] as const,
  /** 所有应用的供应商（前缀，用于整体失效） */
  providersAll: ["providers"] as const,
  providers: (appId: string | undefined) => ["providers", appId] as const,
  failoverQueue: (appId: string) => ["failoverQueue", appId] as const,
  availableProvidersForFailover: (appId: string) =>
    ["availableProvidersForFailover", appId] as const,
  opencodeLiveProviderIds: ["opencodeLiveProviderIds"] as const,
  omoCurrentProviderId: ["omo", "current-provider-id"] as const,
  omoSlimCurrentProviderId: ["omo-slim", "current-provider-id"] as const,
  omoProviderCount: ["omo", "provider-count"] as const,
  omoSlimProviderCount: ["omo-slim", "provider-count"] as const,
  upstreamProxyStatus: ["upstreamProxyStatus"] as const,
  skillsUnmanaged: ["skills", "unmanaged"] as const,
  proxyRunning: ["proxyRunning"] as const,
  globalProxyUrl: ["globalProxyUrl"] as const,
  globalProxyConfig: ["globalProxyConfig"] as const,
  /** 所有应用的自动故障转移开关（前缀，用于整体失效） */
  autoFailoverEnabledAll: ["autoFailoverEnabled"] as const,
  autoFailoverEnabled: (appType: string) =>
    ["autoFailoverEnabled", appType] as const,
  /** 所有供应商健康状态（前缀，用于整体失效） */
  providerHealthAll: ["providerHealth"] as const,
  providerHealth: (providerId: string, appType: string) =>
    ["providerHealth", providerId, appType] as const,
  /** 所有熔断器统计（前缀，用于整体失效） */
  circuitBreakerStatsAll: ["circuitBreakerStats"] as const,
  circuitBreakerStats: (providerId: string, appType: string) =>
    ["circuitBreakerStats", providerId, appType] as const,
  /** 所有会话消息（前缀，用于整体失效） */
  sessionMessagesAll: ["sessionMessages"] as const,
  /** 某个会话文件的消息（前缀：不区分脱敏开关） */
  sessionMessagesFor: (providerId: string, sourcePath: string) =>
    ["sessionMessages", providerId, sourcePath] as const,
  sessionMessages: (
    providerId: string | undefined,
    sourcePath: string | undefined,
    mask: boolean,
  ) => ["sessionMessages", providerId, sourcePath, mask] as const,
  sessionScanIssues: (sessionsUpdatedAt: number) =>
    ["sessionScanIssues", sessionsUpdatedAt] as const,
  /** OMO / OMO Slim 的全部缓存（前缀） */
  omoAll: ["omo"] as const,
  omoSlimAll: ["omo-slim"] as const,
  profileStatusFor: (scope: string | undefined) =>
    ["profileStatus", scope] as const,
  appProxyConfig: (appType: string) => ["appProxyConfig", appType] as const,
  proxyAccessToken: ["proxyAccessToken"] as const,
  routingStrategy: (appType: string) => ["routingStrategy", appType] as const,
  rateLimitCooldowns: (appType: string) =>
    ["rateLimitCooldowns", appType] as const,
  healthProbeHistory: ["healthProbeHistory"] as const,
  modelRoutingValidate: (
    appId: string,
    providerId: string | undefined,
    rules: unknown,
  ) => ["modelRoutingValidate", appId, providerId, rules] as const,
  modelRoutingPreview: (rules: unknown, model: string) =>
    ["modelRoutingPreview", rules, model] as const,
  claudeDesktopDefaultRoutes: ["claudeDesktopDefaultRoutes"] as const,
  /** live 配置相关缓存（前缀：外部修改、备份、活动日志、切换预览） */
  liveConfigAll: ["liveConfig"] as const,
  liveConfigSwitchPreview: (appId: string, providerId: string | undefined) =>
    ["liveConfig", "switchPreview", appId, providerId] as const,
  liveConfigExternalEdits: (appId: string) =>
    ["liveConfig", "externalEdits", appId] as const,
  liveConfigBackups: (appId: string) =>
    ["liveConfig", "backups", appId] as const,
  liveConfigActivity: ["liveConfig", "activity"] as const,
  healthProbeConfig: ["healthProbeConfig"] as const,
  dbBackups: ["db-backups"] as const,
  contentSummary: ["content-summary"] as const,
  remoteSnapshots: (transport: string | null) =>
    ["remote-snapshots", transport] as const,
  /** 跨设备用量（前缀） */
  crossDeviceUsageAll: ["cross-device-usage"] as const,
  crossDeviceUsage: (days: number) => ["cross-device-usage", days] as const,
  modelsDevPricing: ["models-dev-pricing"] as const,
  skillsUpdates: ["skills", "updates"] as const,
  skillsAutoCheckUpdates: ["skills", "autoCheckUpdates"] as const,
  skillsSh: (query: string, limit: number, offset: number) =>
    ["skills", "skillssh", query, limit, offset] as const,
  codexOauthQuota: (accountId: string | null | undefined) =>
    ["codex_oauth", "quota", accountId ?? "default"] as const,
  copilotQuota: (accountId: string | null | undefined) =>
    ["copilot", "quota", accountId ?? "default"] as const,
} as const;
