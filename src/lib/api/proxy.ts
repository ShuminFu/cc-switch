import { typedInvoke } from "./commands";
import type { AppId } from "./types";
import type {
  ProxyConfig,
  ProxyStatus,
  ProxyServerInfo,
  ProxyTakeoverStatus,
  GlobalProxyConfig,
  AppProxyConfig,
  ProxyMetricsSnapshot,
  InspectorSummary,
  InspectorEntry,
} from "@/types/proxy";

export const proxyApi = {
  // ========== 代理服务器控制 API ==========

  // 启动代理服务器
  async startProxyServer(): Promise<ProxyServerInfo> {
    return typedInvoke("start_proxy_server");
  },

  // 停止代理服务器（不恢复/改写接管状态）
  async stopProxyServer(): Promise<void> {
    return typedInvoke("stop_proxy_server");
  },

  // 停止代理服务器并恢复配置
  async stopProxyWithRestore(): Promise<void> {
    return typedInvoke("stop_proxy_with_restore");
  },

  // 获取代理服务器状态
  async getProxyStatus(): Promise<ProxyStatus> {
    return typedInvoke("get_proxy_status");
  },

  // 检查代理服务器是否正在运行
  async isProxyRunning(): Promise<boolean> {
    return typedInvoke("is_proxy_running");
  },

  // 检查是否处于接管模式
  async isLiveTakeoverActive(): Promise<boolean> {
    return typedInvoke("is_live_takeover_active");
  },

  // 代理模式下切换供应商
  async switchProxyProvider(appType: AppId, providerId: string): Promise<void> {
    return typedInvoke("switch_proxy_provider", { appType, providerId });
  },

  // ========== 指标与请求检查器（CCS-308 / CCS-309） ==========

  async getProxyMetrics(): Promise<ProxyMetricsSnapshot> {
    return typedInvoke("get_proxy_metrics");
  },

  async getRequestInspectorEnabled(): Promise<boolean> {
    return typedInvoke("get_request_inspector_enabled");
  },

  /** Disabling also clears everything captured so far (memory only). */
  async setRequestInspectorEnabled(enabled: boolean): Promise<boolean> {
    return typedInvoke("set_request_inspector_enabled", { enabled });
  },

  async listInspectedRequests(): Promise<InspectorSummary[]> {
    return typedInvoke("list_inspected_requests");
  },

  async getInspectedRequest(traceId: string): Promise<InspectorEntry | null> {
    return typedInvoke("get_inspected_request", { traceId });
  },

  async clearInspectedRequests(): Promise<void> {
    await typedInvoke("clear_inspected_requests");
  },

  /** Redacted bundle (secrets masked) for attaching to bug reports. */
  async exportInspectedRequests(): Promise<unknown> {
    return typedInvoke("export_inspected_requests");
  },

  // ========== 接管状态 API ==========

  // 获取各应用接管状态
  async getProxyTakeoverStatus(): Promise<ProxyTakeoverStatus> {
    return typedInvoke("get_proxy_takeover_status");
  },

  // 为指定应用开启/关闭接管
  async setProxyTakeoverForApp(
    appType: AppId,
    enabled: boolean,
  ): Promise<void> {
    return typedInvoke("set_proxy_takeover_for_app", { appType, enabled });
  },

  // ========== Legacy 代理配置 API (兼容) ==========

  // 获取代理配置（旧版 v2 兼容接口）
  async getProxyConfig(): Promise<ProxyConfig> {
    return typedInvoke("get_proxy_config");
  },

  // 更新代理配置（旧版 v2 兼容接口）
  async updateProxyConfig(config: ProxyConfig): Promise<void> {
    return typedInvoke("update_proxy_config", { config });
  },

  // ========== v3+ 全局/应用级配置 API ==========

  // 获取全局代理配置
  async getGlobalProxyConfig(): Promise<GlobalProxyConfig> {
    return typedInvoke("get_global_proxy_config");
  },

  // 更新全局代理配置
  async updateGlobalProxyConfig(config: GlobalProxyConfig): Promise<void> {
    return typedInvoke("update_global_proxy_config", { config });
  },

  // 获取指定应用的代理配置
  async getProxyConfigForApp(appType: AppId): Promise<AppProxyConfig> {
    return typedInvoke("get_proxy_config_for_app", { appType });
  },

  // 更新指定应用的代理配置
  async updateProxyConfigForApp(config: AppProxyConfig): Promise<void> {
    return typedInvoke("update_proxy_config_for_app", { config });
  },

  // ========== 计费默认配置 API ==========

  // 获取默认成本倍率
  async getDefaultCostMultiplier(appType: AppId): Promise<string> {
    return typedInvoke("get_default_cost_multiplier", { appType });
  },

  // 设置默认成本倍率
  async setDefaultCostMultiplier(appType: AppId, value: string): Promise<void> {
    return typedInvoke("set_default_cost_multiplier", { appType, value });
  },

  // 获取计费模式来源
  async getPricingModelSource(appType: AppId): Promise<string> {
    return typedInvoke("get_pricing_model_source", { appType });
  },

  // 设置计费模式来源
  async setPricingModelSource(appType: AppId, value: string): Promise<void> {
    return typedInvoke("set_pricing_model_source", { appType, value });
  },
};
