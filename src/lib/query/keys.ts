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
} as const;
