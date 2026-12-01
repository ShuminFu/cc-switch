import { invoke } from "@tauri-apps/api/core";
import type {
  ProxyConfig,
  ProxyStatus,
  ProxyServerInfo,
  ProxyTakeoverStatus,
  GlobalProxyConfig,
  AppProxyConfig,
} from "@/types/proxy";

/** A named token for one other device (FEAT-03). */
export interface ProxyClientToken {
  id: string;
  name: string;
  token: string;
  createdAt: number;
  /** SEC-09: last use since the app started (unix seconds), if any. */
  lastUsedAt?: number;
  /** SEC-09: address of the device that last used the token. */
  lastPeer?: string;
}

/** SEC-09: self-signed TLS listener for other devices. */
export interface ProxyLanTlsInfo {
  enabled: boolean;
  /** Port the TLS listener is (or will be) bound to. */
  port: number;
  running: boolean;
  /** SHA-256 of the certificate (colon-separated hex), for pinning. */
  certSha256?: string;
  /** `sha256//…` public-key pin (curl `--pinnedpubkey`). */
  spkiSha256?: string;
  certPath?: string;
}

export const proxyApi = {
  // ========== FEAT-03: proxy access tokens ==========

  /** Per-install token every proxy request must carry. */
  async getAccessToken(): Promise<string> {
    return invoke("get_proxy_access_token");
  },

  /** Rotate the per-install token; taken-over apps are re-pointed at it. */
  async regenerateAccessToken(): Promise<string> {
    return invoke("regenerate_proxy_access_token");
  },

  async getLanClientsEnabled(): Promise<boolean> {
    return invoke("get_proxy_lan_clients_enabled");
  },

  async setLanClientsEnabled(enabled: boolean): Promise<void> {
    return invoke("set_proxy_lan_clients_enabled", { enabled });
  },

  async listClientTokens(): Promise<ProxyClientToken[]> {
    return invoke("list_proxy_client_tokens");
  },

  async createClientToken(name: string): Promise<ProxyClientToken> {
    return invoke("create_proxy_client_token", { name });
  },

  async revokeClientToken(id: string): Promise<void> {
    return invoke("revoke_proxy_client_token", { id });
  },

  /** SEC-09: the optional TLS listener for other devices. */
  async getLanTlsInfo(): Promise<ProxyLanTlsInfo> {
    return invoke("get_proxy_lan_tls_info");
  },

  async setLanTlsEnabled(enabled: boolean): Promise<ProxyLanTlsInfo> {
    return invoke("set_proxy_lan_tls_enabled", { enabled });
  },

  // ========== 代理服务器控制 API ==========

  // 启动代理服务器
  async startProxyServer(): Promise<ProxyServerInfo> {
    return invoke("start_proxy_server");
  },

  // 停止代理服务器并恢复配置
  /** Stop the proxy server but keep takeover state (used by the status hook) */
  async stopProxyServer(): Promise<void> {
    return invoke("stop_proxy_server");
  },

  async stopProxyWithRestore(): Promise<void> {
    return invoke("stop_proxy_with_restore");
  },

  // 获取代理服务器状态
  async getProxyStatus(): Promise<ProxyStatus> {
    return invoke("get_proxy_status");
  },

  // 检查代理服务器是否正在运行
  async isProxyRunning(): Promise<boolean> {
    return invoke("is_proxy_running");
  },

  // 检查是否处于接管模式
  async isLiveTakeoverActive(): Promise<boolean> {
    return invoke("is_live_takeover_active");
  },

  // 代理模式下切换供应商
  async switchProxyProvider(
    appType: string,
    providerId: string,
  ): Promise<void> {
    return invoke("switch_proxy_provider", { appType, providerId });
  },

  // ========== 接管状态 API ==========

  // 获取各应用接管状态
  async getProxyTakeoverStatus(): Promise<ProxyTakeoverStatus> {
    return invoke("get_proxy_takeover_status");
  },

  // 为指定应用开启/关闭接管
  async setProxyTakeoverForApp(
    appType: string,
    enabled: boolean,
  ): Promise<void> {
    return invoke("set_proxy_takeover_for_app", { appType, enabled });
  },

  // ========== Legacy 代理配置 API (兼容) ==========

  // 获取代理配置（旧版 v2 兼容接口）
  async getProxyConfig(): Promise<ProxyConfig> {
    return invoke("get_proxy_config");
  },

  // 更新代理配置（旧版 v2 兼容接口）
  async updateProxyConfig(config: ProxyConfig): Promise<void> {
    return invoke("update_proxy_config", { config });
  },

  // ========== v3+ 全局/应用级配置 API ==========

  // 获取全局代理配置
  async getGlobalProxyConfig(): Promise<GlobalProxyConfig> {
    return invoke("get_global_proxy_config");
  },

  // 更新全局代理配置
  async updateGlobalProxyConfig(config: GlobalProxyConfig): Promise<void> {
    return invoke("update_global_proxy_config", { config });
  },

  // 获取指定应用的代理配置
  async getProxyConfigForApp(appType: string): Promise<AppProxyConfig> {
    return invoke("get_proxy_config_for_app", { appType });
  },

  // 更新指定应用的代理配置
  async updateProxyConfigForApp(config: AppProxyConfig): Promise<void> {
    return invoke("update_proxy_config_for_app", { config });
  },

  // ========== 计费默认配置 API ==========

  // 获取默认成本倍率
  async getDefaultCostMultiplier(appType: string): Promise<string> {
    return invoke("get_default_cost_multiplier", { appType });
  },

  // 设置默认成本倍率
  async setDefaultCostMultiplier(
    appType: string,
    value: string,
  ): Promise<void> {
    return invoke("set_default_cost_multiplier", { appType, value });
  },

  // 获取计费模式来源
  async getPricingModelSource(appType: string): Promise<string> {
    return invoke("get_pricing_model_source", { appType });
  },

  // 设置计费模式来源
  async setPricingModelSource(appType: string, value: string): Promise<void> {
    return invoke("set_pricing_model_source", { appType, value });
  },
};
