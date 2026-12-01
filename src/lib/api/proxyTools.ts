import { commands } from "@/types/generated/commands";
import type { CaptureSettings } from "@/types/generated/CaptureSettings";
import type { MetricsSettings } from "@/types/generated/MetricsSettings";
import type { OtelUpdate } from "@/types/generated/OtelUpdate";
import type { ProviderHook } from "@/types/generated/ProviderHook";
import type { ResponseCacheSettings } from "@/types/generated/ResponseCacheSettings";
import type { RoutingRule } from "@/types/generated/RoutingRule";
import type { RoutingSimulationInput } from "@/types/generated/RoutingSimulationInput";
import type { SecretScanSettings } from "@/types/generated/SecretScanSettings";
import type { ShadowSettings } from "@/types/generated/ShadowSettings";

export type { CaptureSettings } from "@/types/generated/CaptureSettings";
export type { CapturedBodies } from "@/types/generated/CapturedBodies";
export type { HookTestResult } from "@/types/generated/HookTestResult";
export type { LiveRequestLog } from "@/types/generated/LiveRequestLog";
export type { MetricsSettings } from "@/types/generated/MetricsSettings";
export type { OtelSettings } from "@/types/generated/OtelSettings";
export type { OtelUpdate } from "@/types/generated/OtelUpdate";
export type { ProviderHook } from "@/types/generated/ProviderHook";
export type { ReplayOutcome } from "@/types/generated/ReplayOutcome";
export type { ReplayResult } from "@/types/generated/ReplayResult";
export type { ResponseCacheSettings } from "@/types/generated/ResponseCacheSettings";
export type { RoutingConditions } from "@/types/generated/RoutingConditions";
export type { RoutingRule } from "@/types/generated/RoutingRule";
export type { RoutingTimeWindow } from "@/types/generated/RoutingTimeWindow";
export type { RouteDecision } from "@/types/generated/RouteDecision";
export type { RoutingSimulationInput } from "@/types/generated/RoutingSimulationInput";
export type { RoutingSimulationResult } from "@/types/generated/RoutingSimulationResult";
export type { SecretScanMode } from "@/types/generated/SecretScanMode";
export type { SecretScanSettings } from "@/types/generated/SecretScanSettings";
export type { ShadowComparisonRow } from "@/types/generated/ShadowComparisonRow";
export type { ShadowSettings } from "@/types/generated/ShadowSettings";

/** Apps the proxy traffic tools apply to. */
export const PROXY_TOOL_APPS = ["claude", "codex", "gemini"] as const;
export type ProxyToolApp = (typeof PROXY_TOOL_APPS)[number];

/** Proxy traffic tools (PX-02..PX-12). */
export const proxyToolsApi = {
  getRoutingRules: (appType: string) => commands.getRoutingRules(appType),
  saveRoutingRules: (appType: string, rules: RoutingRule[]) =>
    commands.saveRoutingRules(appType, rules),
  /** RT-06: dry-run provider selection. */
  simulateRouting: (appType: string, input: RoutingSimulationInput) =>
    commands.simulateRouting(appType, input),
  /** RT-08: secret scanning of outbound prompts. */
  getSecretScanSettings: (appType: string) =>
    commands.getSecretScanSettings(appType),
  saveSecretScanSettings: (appType: string, settings: SecretScanSettings) =>
    commands.saveSecretScanSettings(appType, settings),
  getLiveRequestLogs: (appType?: string, limit?: number) =>
    commands.getLiveRequestLogs(appType, limit),
  getCapturedBodies: (captureId: string) =>
    commands.getCapturedBodies(captureId),
  getCaptureSettings: () => commands.getCaptureSettings(),
  saveCaptureSettings: (settings: CaptureSettings) =>
    commands.saveCaptureSettings(settings),
  replayRequest: (captureId: string, providerId: string) =>
    commands.replayRequest(captureId, providerId),
  getShadowSettings: (appType: string) => commands.getShadowSettings(appType),
  saveShadowSettings: (appType: string, settings: ShadowSettings) =>
    commands.saveShadowSettings(appType, settings),
  getShadowComparison: (appType: string, since?: number) =>
    commands.getShadowComparison(appType, since),
  getResponseCacheSettings: (appType: string) =>
    commands.getResponseCacheSettings(appType),
  saveResponseCacheSettings: (
    appType: string,
    settings: ResponseCacheSettings,
  ) => commands.saveResponseCacheSettings(appType, settings),
  getProviderHooks: (appType: string) => commands.getProviderHooks(appType),
  saveProviderHook: (hook: ProviderHook) => commands.saveProviderHook(hook),
  testProviderHook: (script: string, request: unknown, response?: unknown) =>
    commands.testProviderHook(script, request, response),
  getMetricsSettings: () => commands.getMetricsSettings(),
  saveMetricsSettings: (settings: MetricsSettings) =>
    commands.saveMetricsSettings(settings),
  /** OB-08: OpenTelemetry trace export. */
  getOtelSettings: () => commands.getOtelSettings(),
  saveOtelSettings: (update: OtelUpdate) =>
    commands.saveOtelSettings({ update }),
};
