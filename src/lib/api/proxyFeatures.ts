import { commands } from "./bindings/proxy_features";
import { unwrap } from "@/lib/api/invoke";

/** 由 Rust 生成（PRX-F1..F4） */
export type ModelRoutingRule =
  import("./bindings/proxy_features").ModelRoutingRule;
export type RuleMatch = import("./bindings/proxy_features").RuleMatch;
export type RuleValidationError =
  import("./bindings/proxy_features").RuleValidationError;
export type BreakerDashboard =
  import("./bindings/proxy_features").BreakerDashboard;
export type BreakerDashboardEntry =
  import("./bindings/proxy_features").BreakerDashboardEntry;
export type HealthProbeConfig =
  import("./bindings/proxy_features").HealthProbeConfig;
export type ProbeRecord = import("./bindings/proxy_features").ProbeRecord;
export type InspectorSnapshot =
  import("./bindings/proxy_features").InspectorSnapshot;
export type InspectorEntry = import("./bindings/proxy_features").InspectorEntry;
export type ReplayResult = import("./bindings/proxy_features").ReplayResult;

export const proxyFeaturesApi = {
  // PRX-F1
  validateModelRoutingRules(
    appType: string,
    providerId: string | null,
    rules: ModelRoutingRule[],
  ): Promise<RuleValidationError[]> {
    return unwrap(
      commands.validateModelRoutingRules(appType, providerId, rules),
    );
  },
  previewModelRouting(
    rules: ModelRoutingRule[],
    model: string,
  ): Promise<RuleMatch | null> {
    return commands.previewModelRouting(rules, model);
  },

  // PRX-F4
  getBreakerDashboard(appType: string): Promise<BreakerDashboard> {
    return unwrap(commands.getBreakerDashboard(appType));
  },
  clearRateLimitCooldown(appType: string, providerId: string): Promise<void> {
    return unwrap(commands.clearRateLimitCooldown(appType, providerId));
  },

  // PRX-F2
  getHealthProbeConfig(): Promise<HealthProbeConfig> {
    return unwrap(commands.getHealthProbeConfig());
  },
  setHealthProbeConfig(config: HealthProbeConfig): Promise<HealthProbeConfig> {
    return unwrap(commands.setHealthProbeConfig(config));
  },
  getHealthProbeHistory(appType: string | null): Promise<ProbeRecord[]> {
    return unwrap(commands.getHealthProbeHistory(appType));
  },
  probeProviderNow(appType: string, providerId: string): Promise<ProbeRecord> {
    return unwrap(commands.probeProviderNow(appType, providerId));
  },

  // PRX-F3
  getInspectorEntries(): Promise<InspectorSnapshot> {
    return unwrap(commands.getInspectorEntries());
  },
  clearInspectorEntries(): Promise<void> {
    return unwrap(commands.clearInspectorEntries());
  },
  replayInspectorEntry(
    entryId: number,
    providerId: string,
  ): Promise<ReplayResult> {
    // 调用方必须先取得用户确认（会发出真实的计费请求）
    return unwrap(commands.replayInspectorEntry(entryId, providerId, true));
  },
};
