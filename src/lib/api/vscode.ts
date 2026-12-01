import { commands as importexportCommands } from "./bindings/import_export";
import {
  commands as providerCommands,
  type EndpointLatency,
} from "./bindings/provider";
import { unwrap } from "@/lib/api/invoke";
import type { CustomEndpoint } from "@/types";
import type { AppId } from "./types";
import { checkProviderSettings } from "@/lib/schemas/providerSettings";

/** 端点测速结果（由 Rust 生成，REF-02） */
export type EndpointLatencyResult = EndpointLatency;

const LIVE_SETTINGS_APPS = new Set<AppId>([
  "claude",
  "codex",
  "gemini",
  "grokbuild",
]);

export const vscodeApi = {
  async getLiveProviderSettings(appId: AppId) {
    const settings = await unwrap(
      providerCommands.readLiveProviderSettings(appId),
    );
    // REF-24: warn (never reject or rewrite) when the live shape drifts.
    // Additive apps (OpenCode/OpenClaw/Hermes) return their whole config file
    // here rather than one provider's settings, so only switch-mode apps are
    // checked.
    if (LIVE_SETTINGS_APPS.has(appId)) {
      checkProviderSettings(appId, settings, { providerId: "(live)" });
    }
    return settings;
  },

  async testApiEndpoints(
    urls: string[],
    options?: { timeoutSecs?: number },
  ): Promise<EndpointLatencyResult[]> {
    return await unwrap(
      providerCommands.testApiEndpoints(urls, options?.timeoutSecs ?? null),
    );
  },

  async getCustomEndpoints(
    appId: AppId,
    providerId: string,
  ): Promise<CustomEndpoint[]> {
    return await unwrap(providerCommands.getCustomEndpoints(appId, providerId));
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
