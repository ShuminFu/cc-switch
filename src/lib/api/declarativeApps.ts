import { commands } from "@/types/generated/commands";
import type { AppSpec } from "@/types/generated/AppSpec";
import type { DeclarativeAppInfo } from "@/types/generated/DeclarativeAppInfo";
import type { DeclarativeAppState } from "@/types/generated/DeclarativeAppState";
import type { DeclarativeProvider } from "@/types/generated/DeclarativeProvider";
import type { PluginInfo } from "@/types/generated/PluginInfo";

export type {
  AppSpec,
  DeclarativeAppInfo,
  DeclarativeAppState,
  DeclarativeProvider,
  PluginInfo,
};

/** PL-06: CLIs supported through declarative specs (built-in + plugins). */
export const declarativeAppsApi = {
  list: () => commands.listDeclarativeApps(),
  saveProvider: (appId: string, provider: DeclarativeProvider) =>
    commands.saveDeclarativeProvider(appId, provider),
  deleteProvider: (appId: string, providerId: string) =>
    commands.deleteDeclarativeProvider(appId, providerId),
  /** Writes the provider into the app's declared files. */
  switchProvider: (appId: string, providerId: string) =>
    commands.switchDeclarativeProvider(appId, providerId),
  setMcpServers: (appId: string, serverIds: string[]) =>
    commands.setDeclarativeMcpServers(appId, serverIds),
  importMcp: (appId: string) => commands.importDeclarativeMcp(appId),
};

/** PL-05: declarative plugins from the plugins folder. */
export const pluginsApi = {
  list: () => commands.listPlugins(),
  setEnabled: (id: string, enabled: boolean) =>
    commands.setPluginEnabled(id, enabled),
  dir: () => commands.getPluginsDir(),
};

export const declarativeAppsKey = ["declarativeApps"] as const;
export const pluginsKey = ["plugins"] as const;
