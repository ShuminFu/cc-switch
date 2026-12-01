import { commands } from "@/types/generated/commands";
import type { AppSpec } from "@/types/generated/AppSpec";
import type { DeclarativeAppInfo } from "@/types/generated/DeclarativeAppInfo";
import type { DeclarativeAppState } from "@/types/generated/DeclarativeAppState";
import type { DeclarativeProvider } from "@/types/generated/DeclarativeProvider";
import type { PluginInfo } from "@/types/generated/PluginInfo";
import type { CatalogPluginInfo } from "@/types/generated/CatalogPluginInfo";
import type { PluginUsageTemplate } from "@/types/generated/PluginUsageTemplate";

export type {
  AppSpec,
  DeclarativeAppInfo,
  DeclarativeAppState,
  DeclarativeProvider,
  PluginInfo,
  CatalogPluginInfo,
  PluginUsageTemplate,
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
  /** CA-21: sync exactly these installed skills into the app's skills folder. */
  setSkills: (appId: string, directories: string[]) =>
    commands.setDeclarativeSkills({ appId, directories }),
};

/** PL-05: declarative plugins from the plugins folder. */
export const pluginsApi = {
  list: () => commands.listPlugins(),
  setEnabled: (id: string, enabled: boolean) =>
    commands.setPluginEnabled(id, enabled),
  dir: () => commands.getPluginsDir(),
  /** CA-19: plugins of the signed catalog. */
  catalog: () => commands.listCatalogPlugins(),
  installFromCatalog: (id: string) => commands.installCatalogPlugin({ id }),
  removeCatalogPlugin: (id: string) => commands.removeCatalogPlugin({ id }),
  /** CA-20: usage-script templates of enabled plugins. */
  usageTemplates: () => commands.listPluginUsageTemplates(),
};

export const declarativeAppsKey = ["declarativeApps"] as const;
export const pluginsKey = ["plugins"] as const;
export const pluginUsageTemplatesKey = ["plugins", "usageTemplates"] as const;
