/**
 * 集中定义的 react-query key（REF-03）。
 *
 * 值与原先散落各处的字面量完全相同（前缀失效语义不变），只是集中到一处，
 * 避免拼写不一致与漏改。新代码请优先使用这里的工厂。
 */
export const queryKeys = {
  settings: ["settings"] as const,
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
} as const;
