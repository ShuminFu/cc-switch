import { commands } from "@/types/generated/commands";
import type { CustomEndpoint } from "@/types";
import type { AppId } from "./types";

import type { EndpointLatency } from "@/types/generated/EndpointLatency";

export type { EndpointLatency as EndpointLatencyResult };

export const vscodeApi = {
  async getLiveProviderSettings(appId: AppId) {
    return await commands.readLiveProviderSettings({ app: appId });
  },

  async testApiEndpoints(
    urls: string[],
    options?: { timeoutSecs?: number },
  ): Promise<EndpointLatency[]> {
    return await commands.testApiEndpoints({
      urls,
      timeoutSecs: options?.timeoutSecs,
    });
  },

  async getCustomEndpoints(
    appId: AppId,
    providerId: string,
  ): Promise<CustomEndpoint[]> {
    return await commands.getCustomEndpoints({
      app: appId,
      providerId: providerId,
    });
  },

  async addCustomEndpoint(
    appId: AppId,
    providerId: string,
    url: string,
  ): Promise<void> {
    await commands.addCustomEndpoint({
      app: appId,
      providerId: providerId,
      url,
    });
  },

  async removeCustomEndpoint(
    appId: AppId,
    providerId: string,
    url: string,
  ): Promise<void> {
    await commands.removeCustomEndpoint({
      app: appId,
      providerId: providerId,
      url,
    });
  },

  async updateEndpointLastUsed(
    appId: AppId,
    providerId: string,
    url: string,
  ): Promise<void> {
    await commands.updateEndpointLastUsed({
      app: appId,
      providerId: providerId,
      url,
    });
  },

  async exportConfigToFile(filePath: string) {
    return await commands.exportConfigToFile({
      filePath,
    });
  },

  async importConfigFromFile(filePath: string) {
    return await commands.importConfigFromFile({
      filePath,
    });
  },

  async saveFileDialog(defaultName: string): Promise<string | null> {
    return await commands.saveFileDialog({
      defaultName,
    });
  },

  async openFileDialog(): Promise<string | null> {
    return await commands.openFileDialog();
  },
};
