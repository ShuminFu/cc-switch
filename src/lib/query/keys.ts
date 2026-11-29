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
  },
  claudeDesktopStatus: ["claudeDesktopStatus"] as const,
} as const;
