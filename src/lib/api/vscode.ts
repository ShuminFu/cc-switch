import { commands as importexportCommands } from "./bindings/import_export";
import { commands as providerCommands } from "./bindings/provider";
import { unwrap, unwrapAs } from "@/lib/api/invoke";
import type { CustomEndpoint } from "@/types";
import type { AppId } from "./types";

export interface EndpointLatencyResult {
  url: string;
  /** 3 次采样的中位数（毫秒） */
  latency: number | null;
  /** 采样抖动：最大值 - 最小值（毫秒，PLAT-11） */
  jitter?: number;
  status?: number;
  error?: string;
}

export const vscodeApi = {
  async getLiveProviderSettings(appId: AppId) {
    return await unwrap(providerCommands.readLiveProviderSettings(appId));
  },

  async testApiEndpoints(
    urls: string[],
    options?: { timeoutSecs?: number },
  ): Promise<EndpointLatencyResult[]> {
    return await unwrapAs(
      providerCommands.testApiEndpoints(urls, options?.timeoutSecs ?? null),
    );
  },

  async getCustomEndpoints(
    appId: AppId,
    providerId: string,
  ): Promise<CustomEndpoint[]> {
    return await unwrapAs(
      providerCommands.getCustomEndpoints(appId, providerId),
    );
  },

  async addCustomEndpoint(
    appId: AppId,
    providerId: string,
    url: string,
  ): Promise<void> {
    await unwrap(providerCommands.addCustomEndpoint(appId, providerId, url));
  },

  async removeCustomEndpoint(
    appId: AppId,
    providerId: string,
    url: string,
  ): Promise<void> {
    await unwrap(providerCommands.removeCustomEndpoint(appId, providerId, url));
  },

  async updateEndpointLastUsed(
    appId: AppId,
    providerId: string,
    url: string,
  ): Promise<void> {
    await unwrap(
      providerCommands.updateEndpointLastUsed(appId, providerId, url),
    );
  },

  async exportConfigToFile(filePath: string) {
    return await unwrap(importexportCommands.exportConfigToFile(filePath));
  },

  async importConfigFromFile(filePath: string) {
    return await unwrap(importexportCommands.importConfigFromFile(filePath));
  },

  async saveFileDialog(defaultName: string): Promise<string | null> {
    return await unwrap(
      importexportCommands.saveFileDialog(defaultName, null, null),
    );
  },

  async openFileDialog(): Promise<string | null> {
    return await unwrap(importexportCommands.openFileDialog(null, null));
  },
};
