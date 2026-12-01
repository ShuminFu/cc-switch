/**
 * Local proxy, takeover, failover, circuit breaker, upstream proxy and
 * inbound keys.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { AppId } from "../types";
import type {
  DetectedProxy,
  ProxyTestResult,
  UpstreamProxyStatus,
} from "../globalProxy";
import type { ProviderHealthDashboard } from "../health";
import type { Provider } from "@/types";
import type {
  AppProxyConfig,
  CircuitBreakerConfig,
  CircuitBreakerStats,
  CreatedInboundKey,
  FailoverQueueItem,
  GlobalProxyConfig,
  InboundKeyInput,
  InboundKeyView,
  InspectorEntry,
  InspectorSummary,
  ProviderHealth,
  ProxyConfig,
  ProxyMetricsSnapshot,
  ProxyServerInfo,
  ProxyStatus,
  ProxyTakeoverStatus,
} from "@/types/proxy";

export interface ProxyCommands {
  add_to_failover_queue: {
    args: { appType: AppId; providerId: string };
    result: void;
  };
  clear_inspected_requests: {
    args: void;
    result: void;
  };
  create_inbound_key: {
    args: { input: InboundKeyInput };
    result: CreatedInboundKey;
  };
  delete_inbound_key: {
    args: { id: string };
    result: boolean;
  };
  export_inspected_requests: {
    args: void;
    /** Redacted JSON bundle for bug reports. */
    result: unknown;
  };
  get_all_provider_health: {
    args: { appType: AppId };
    result: ProviderHealth[];
  };
  get_auto_failover_enabled: {
    args: { appType: AppId };
    result: boolean;
  };
  get_available_providers_for_failover: {
    args: { appType: AppId };
    result: Provider[];
  };
  get_circuit_breaker_config: {
    args: void;
    result: CircuitBreakerConfig;
  };
  get_circuit_breaker_stats: {
    args: { providerId: string; appType: AppId };
    result: CircuitBreakerStats | null;
  };
  get_default_cost_multiplier: {
    args: { appType: AppId };
    result: string;
  };
  get_failover_queue: {
    args: { appType: AppId };
    result: FailoverQueueItem[];
  };
  get_global_proxy_config: {
    args: void;
    result: GlobalProxyConfig;
  };
  get_global_proxy_url: {
    args: void;
    result: string | null;
  };
  get_inspected_request: {
    args: { traceId: string };
    result: InspectorEntry | null;
  };
  get_pricing_model_source: {
    args: { appType: AppId };
    result: string;
  };
  get_provider_health: {
    args: { providerId: string; appType: AppId };
    result: ProviderHealth;
  };
  get_provider_health_dashboard: {
    args: void;
    result: ProviderHealthDashboard;
  };
  get_proxy_config: {
    args: void;
    result: ProxyConfig;
  };
  get_proxy_config_for_app: {
    args: { appType: AppId };
    result: AppProxyConfig;
  };
  get_proxy_metrics: {
    args: void;
    result: ProxyMetricsSnapshot;
  };
  get_proxy_status: {
    args: void;
    result: ProxyStatus;
  };
  get_proxy_takeover_status: {
    args: void;
    result: ProxyTakeoverStatus;
  };
  get_request_inspector_enabled: {
    args: void;
    result: boolean;
  };
  get_upstream_proxy_status: {
    args: void;
    result: UpstreamProxyStatus;
  };
  is_live_takeover_active: {
    args: void;
    result: boolean;
  };
  is_proxy_running: {
    args: void;
    result: boolean;
  };
  list_inbound_keys: {
    args: void;
    result: InboundKeyView[];
  };
  list_inspected_requests: {
    args: void;
    result: InspectorSummary[];
  };
  remove_from_failover_queue: {
    args: { appType: AppId; providerId: string };
    result: void;
  };
  reset_circuit_breaker: {
    args: { providerId: string; appType: AppId };
    result: void;
  };
  rotate_claude_desktop_gateway_token: {
    args: void;
    result: boolean;
  };
  rotate_inbound_key: {
    args: { id: string; graceMinutes: number };
    result: CreatedInboundKey;
  };
  scan_local_proxies: {
    args: void;
    result: DetectedProxy[];
  };
  set_auto_failover_enabled: {
    args: { appType: AppId; enabled: boolean };
    result: void;
  };
  set_default_cost_multiplier: {
    args: { appType: AppId; value: string };
    result: void;
  };
  set_global_proxy_url: {
    args: { url: string };
    result: void;
  };
  set_pricing_model_source: {
    args: { appType: AppId; value: string };
    result: void;
  };
  set_proxy_takeover_for_app: {
    args: { appType: AppId; enabled: boolean };
    result: void;
  };
  set_request_inspector_enabled: {
    args: { enabled: boolean };
    result: boolean;
  };
  start_proxy_server: {
    args: void;
    result: ProxyServerInfo;
  };
  stop_proxy_server: {
    args: void;
    result: void;
  };
  stop_proxy_with_restore: {
    args: void;
    result: void;
  };
  switch_proxy_provider: {
    args: { appType: AppId; providerId: string };
    result: void;
  };
  test_proxy_url: {
    args: { url: string };
    result: ProxyTestResult;
  };
  update_circuit_breaker_config: {
    args: { config: CircuitBreakerConfig };
    result: void;
  };
  update_global_proxy_config: {
    args: { config: GlobalProxyConfig };
    result: void;
  };
  update_inbound_key: {
    args: { id: string; input: InboundKeyInput };
    result: InboundKeyView;
  };
  update_proxy_config: {
    args: { config: ProxyConfig };
    result: void;
  };
  update_proxy_config_for_app: {
    args: { config: AppProxyConfig };
    result: void;
  };
}
