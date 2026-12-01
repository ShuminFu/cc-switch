/**
 * UX-08: the settings that "Search settings" can find, with the tab they live
 * on and — for accordion sections — the section to open. Titles and
 * descriptions are i18n keys, so the search runs in the UI language.
 */
export type SettingsTab =
  | "general"
  | "proxy"
  | "auth"
  | "advanced"
  | "usage"
  | "about";

export interface SettingsSearchEntry {
  /** Matches a `data-settings-section` attribute when the page has one. */
  id: string;
  tab: SettingsTab;
  titleKey: string;
  /** Extra text that should also match (descriptions, synonyms). */
  extraKeys?: string[];
}

export const SETTINGS_TAB_LABEL_KEYS: Record<SettingsTab, string> = {
  general: "settings.tabGeneral",
  proxy: "settings.tabProxy",
  auth: "settings.tabAuth",
  advanced: "settings.tabAdvanced",
  usage: "usage.title",
  about: "common.about",
};

export const SETTINGS_SEARCH_INDEX: SettingsSearchEntry[] = [
  {
    id: "language",
    tab: "general",
    titleKey: "settings.language",
    extraKeys: ["settings.languageHint"],
  },
  {
    id: "theme",
    tab: "general",
    titleKey: "settings.theme",
    extraKeys: ["settings.themeHint"],
  },
  {
    id: "appVisibility",
    tab: "general",
    titleKey: "settings.appVisibility.title",
  },
  {
    id: "skillStorage",
    tab: "general",
    titleKey: "settings.skillStorage.title",
  },
  { id: "skillSync", tab: "general", titleKey: "settings.skillSync.title" },
  {
    id: "codexAuth",
    tab: "general",
    titleKey: "settings.codexAuth",
    extraKeys: [
      "settings.preserveCodexOfficialAuthOnSwitch",
      "settings.unifyCodexSessionHistory",
    ],
  },
  {
    id: "launchOnStartup",
    tab: "general",
    titleKey: "settings.launchOnStartup",
    extraKeys: ["settings.launchOnStartupDescription"],
  },
  {
    id: "autoCheckUpdates",
    tab: "general",
    titleKey: "settings.autoCheckUpdates",
    extraKeys: ["settings.autoCheckUpdatesDescription"],
  },
  {
    id: "minimizeToTray",
    tab: "general",
    titleKey: "settings.minimizeToTray",
    extraKeys: ["settings.minimizeToTrayDescription"],
  },
  {
    id: "claudePlugin",
    tab: "general",
    titleKey: "settings.enableClaudePluginIntegration",
  },
  {
    id: "lightweightMode",
    tab: "general",
    titleKey: "settings.lightweightMode.title",
    extraKeys: ["settings.lightweightMode.description"],
  },
  { id: "terminal", tab: "general", titleKey: "settings.terminal.title" },
  { id: "proxy", tab: "proxy", titleKey: "settings.advanced.proxy.title" },
  {
    id: "failover",
    tab: "proxy",
    titleKey: "settings.advanced.failover.title",
  },
  {
    id: "rectifier",
    tab: "proxy",
    titleKey: "settings.advanced.rectifier.title",
  },
  {
    id: "copilotOptimizer",
    tab: "proxy",
    titleKey: "settings.copilotOptimizer.title",
  },
  {
    id: "globalProxy",
    tab: "proxy",
    titleKey: "settings.advanced.globalProxy.title",
  },
  { id: "authCenter", tab: "auth", titleKey: "settings.authCenter.title" },
  {
    id: "directory",
    tab: "advanced",
    titleKey: "settings.advanced.configDir.title",
    extraKeys: ["settings.advanced.configDir.description"],
  },
  {
    id: "data",
    tab: "advanced",
    titleKey: "settings.advanced.data.title",
    extraKeys: ["settings.advanced.data.description"],
  },
  {
    id: "backup",
    tab: "advanced",
    titleKey: "settings.advanced.backup.title",
    extraKeys: ["settings.advanced.backup.description"],
  },
  {
    id: "cloudSync",
    tab: "advanced",
    titleKey: "settings.advanced.cloudSync.title",
    extraKeys: ["settings.advanced.cloudSync.description"],
  },
  {
    id: "connectivityCheck",
    tab: "advanced",
    titleKey: "settings.advanced.connectivityCheck.title",
  },
  {
    id: "logConfig",
    tab: "advanced",
    titleKey: "settings.advanced.logConfig.title",
    extraKeys: ["settings.advanced.logConfig.description"],
  },
  {
    id: "healthCheck",
    tab: "advanced",
    titleKey: "settings.health.title",
    extraKeys: ["settings.health.description"],
  },
  { id: "usage", tab: "usage", titleKey: "usage.title" },
  {
    id: "updates",
    tab: "about",
    titleKey: "settings.checkForUpdates",
  },
];

const normalise = (s: string) => s.toLocaleLowerCase().normalize("NFKC");

/** Entries whose translated title or extra text contains every query word. */
export function searchSettings(
  query: string,
  t: (key: string) => string,
  index: SettingsSearchEntry[] = SETTINGS_SEARCH_INDEX,
): SettingsSearchEntry[] {
  const words = normalise(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return index.filter((entry) => {
    const haystack = normalise(
      [entry.titleKey, ...(entry.extraKeys ?? [])].map((k) => t(k)).join(" "),
    );
    return words.every((w) => haystack.includes(w));
  });
}
