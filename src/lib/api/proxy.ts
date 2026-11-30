import { commands as proxyCommands } from "./bindings/proxy";
import { unwrap, unwrapAs } from "@/lib/api/invoke";
import type {
  ProxyConfig,
  ProxyStatus,
  ProxyServerInfo,
  ProxyTakeoverStatus,
  GlobalProxyConfig,
  AppProxyConfig,
} from "@/types/proxy";

export const proxyApi = {
  // ========== 代理服务器控制 API ==========

  // 启动代理服务器
  async startProxyServer(): Promise<ProxyServerInfo> {
    return unwrap(proxyCommands.startProxyServer());
  },

  // 停止代理服务器（不恢复接管配置）
  async stopProxyServer(): Promise<void> {
    return unwrap(proxyCommands.stopProxyServer());
  },

  // 停止代理服务器并恢复配置
  async stopProxyWithRestore(): Promise<void> {
    return unwrap(proxyCommands.stopProxyWithRestore());
  },

  // 获取（必要时生成）局域网访问令牌
  async getProxyAccessToken(): Promise<string> {
    return unwrap(proxyCommands.getProxyAccessToken());
  },

  // 重新生成局域网访问令牌
  async rotateProxyAccessToken(): Promise<string> {
    return unwrap(proxyCommands.rotateProxyAccessToken());
  },

  // 获取代理服务器状态
  async getProxyStatus(): Promise<ProxyStatus> {
    return unwrap(proxyCommands.getProxyStatus());
  },

  // 检查代理服务器是否正在运行
  async isProxyRunning(): Promise<boolean> {
    return unwrap(proxyCommands.isProxyRunning());
  },

  // 检查是否处于接管模式
  async isLiveTakeoverActive(): Promise<boolean> {
    return unwrap(proxyCommands.isLiveTakeoverActive());
  },

  // 代理模式下切换供应商
  async switchProxyProvider(
    appType: string,
    providerId: string,
  ): Promise<void> {
    return unwrap(proxyCommands.switchProxyProvider(appType, providerId));
  },

  // ========== 接管状态 API ==========

  // 获取各应用接管状态
  async getProxyTakeoverStatus(): Promise<ProxyTakeoverStatus> {
    return unwrap(proxyCommands.getProxyTakeoverStatus());
  },

  // 为指定应用开启/关闭接管
  async setProxyTakeoverForApp(
    appType: string,
    enabled: boolean,
  ): Promise<void> {
    return unwrap(proxyCommands.setProxyTakeoverForApp(appType, enabled));
  },

  // ========== Legacy 代理配置 API (兼容) ==========

  // 获取代理配置（旧版 v2 兼容接口）
  async getProxyConfig(): Promise<ProxyConfig> {
    return unwrapAs(proxyCommands.getProxyConfig());
  },

  // 更新代理配置（旧版 v2 兼容接口）
  async updateProxyConfig(config: ProxyConfig): Promise<void> {
    return unwrap(proxyCommands.updateProxyConfig(config));
  },

  // ========== v3+ 全局/应用级配置 API ==========

  // 获取全局代理配置
  async getGlobalProxyConfig(): Promise<GlobalProxyConfig> {
    return unwrap(proxyCommands.getGlobalProxyConfig());
  },

  // 更新全局代理配置
  async updateGlobalProxyConfig(config: GlobalProxyConfig): Promise<void> {
    return unwrap(proxyCommands.updateGlobalProxyConfig(config));
  },

  // 获取指定应用的代理配置
  async getProxyConfigForApp(appType: string): Promise<AppProxyConfig> {
    return unwrap(proxyCommands.getProxyConfigForApp(appType));
  },

  // 更新指定应用的代理配置
  async updateProxyConfigForApp(config: AppProxyConfig): Promise<void> {
    return unwrap(proxyCommands.updateProxyConfigForApp(config));
  },

  // ========== 计费默认配置 API ==========

  // 获取默认成本倍率
  async getDefaultCostMultiplier(appType: string): Promise<string> {
    return unwrap(proxyCommands.getDefaultCostMultiplier(appType));
  },

  // 设置默认成本倍率
  async setDefaultCostMultiplier(
    appType: string,
    value: string,
  ): Promise<void> {
    return unwrap(proxyCommands.setDefaultCostMultiplier(appType, value));
  },

  // 获取计费模式来源
  async getPricingModelSource(appType: string): Promise<string> {
    return unwrap(proxyCommands.getPricingModelSource(appType));
  },

  // 设置计费模式来源
  async setPricingModelSource(appType: string, value: string): Promise<void> {
    return unwrap(proxyCommands.setPricingModelSource(appType, value));
  },
};
