/**
 * UX-16: every setting, for settings search and deep links.
 *
 * `tab` is the settings tab, `section` the accordion item inside it
 * (`data-settings-section` in the DOM) and `anchor` the element to scroll to
 * (`data-setting-id`, defaults to `id`). Labels and descriptions are i18n
 * keys, so search works in every UI language. tests/lib/settingsRegistry
 * checks that every `data-setting-id` in the settings UI is listed here and
 * that each entry is found by its translated label in all locales.
 */

export type SettingsTab =
  | "general"
  | "proxy"
  | "auth"
  | "advanced"
  | "usage"
  | "about";

export interface SettingEntry {
  id: string;
  tab: SettingsTab;
  section?: string;
  anchor?: string;
  labelKey: string;
  descriptionKey?: string;
}

export const SETTINGS_TAB_LABEL_KEYS: Record<SettingsTab, string> = {
  general: "settings.tabGeneral",
  proxy: "settings.tabProxy",
  auth: "settings.tabAuth",
  advanced: "settings.tabAdvanced",
  usage: "usage.title",
  about: "common.about",
};

const general = (
  id: string,
  labelKey: string,
  descriptionKey?: string,
  anchor?: string,
): SettingEntry => ({ id, tab: "general", labelKey, descriptionKey, anchor });

const inSection = (
  tab: SettingsTab,
  section: string,
  id: string,
  labelKey: string,
  descriptionKey?: string,
  anchor?: string,
): SettingEntry => ({
  id,
  tab,
  section,
  labelKey,
  descriptionKey,
  anchor,
});

export const SETTINGS_REGISTRY: SettingEntry[] = [
  // General
  general("language", "settings.language", "settings.languageHint"),
  general("theme", "settings.theme", "settings.themeHint"),
  general("highContrast", "settings.highContrast", "settings.highContrastHint"),
  general("accentColor", "settings.accentColor", "settings.accentColorHint"),
  general(
    "reduceMotion",
    "settings.display.motion",
    "settings.display.motionHint",
  ),
  general("uiZoom", "settings.display.zoom", "settings.display.zoomHint"),
  general(
    "startView",
    "settings.display.startHome",
    "settings.display.startHomeHint",
  ),
  general(
    "onboarding",
    "ux.onboarding.settingsTitle",
    "ux.onboarding.settingsHint",
  ),
  general(
    "appVisibility",
    "settings.appVisibility.title",
    "settings.appVisibility.description",
  ),
  general(
    "showProfileSwitcher",
    "settings.appVisibility.showProfileSwitcher",
    "settings.appVisibility.showProfileSwitcherDescription",
    "appVisibility",
  ),
  general(
    "skillStorage",
    "settings.skillStorage.title",
    "settings.skillStorage.description",
  ),
  general(
    "skillSync",
    "settings.skillSync.title",
    "settings.skillSync.description",
  ),
  general(
    "preserveCodexOfficialAuth",
    "settings.preserveCodexOfficialAuthOnSwitch",
    "settings.preserveCodexOfficialAuthOnSwitchDescription",
    "codexAuth",
  ),
  general(
    "unifyCodexSessionHistory",
    "settings.unifyCodexSessionHistory",
    "settings.unifyCodexSessionHistoryDescription",
    "codexAuth",
  ),
  general(
    "windowBehavior",
    "settings.windowBehavior",
    "settings.windowBehaviorHint",
  ),
  general(
    "launchOnStartup",
    "settings.launchOnStartup",
    "settings.launchOnStartupDescription",
    "windowBehavior",
  ),
  general(
    "silentStartup",
    "settings.silentStartup",
    "settings.silentStartupDescription",
    "windowBehavior",
  ),
  general(
    "minimizeToTray",
    "settings.minimizeToTray",
    "settings.minimizeToTrayDescription",
    "windowBehavior",
  ),
  general(
    "useAppWindowControls",
    "settings.useAppWindowControls",
    "settings.useAppWindowControlsDescription",
    "windowBehavior",
  ),
  general(
    "enableClaudePluginIntegration",
    "settings.enableClaudePluginIntegration",
    "settings.enableClaudePluginIntegrationDescription",
    "windowBehavior",
  ),
  general(
    "skipClaudeOnboarding",
    "settings.skipClaudeOnboarding",
    "settings.skipClaudeOnboardingDescription",
    "windowBehavior",
  ),
  general(
    "paletteHotkey",
    "settings.paletteHotkey.title",
    "settings.paletteHotkey.description",
  ),
  general(
    "terminal",
    "settings.terminal.title",
    "settings.terminal.description",
  ),

  // Routing (proxy)
  inSection(
    "proxy",
    "proxy",
    "localRouting",
    "settings.advanced.proxy.title",
    "settings.advanced.proxy.description",
  ),
  inSection(
    "proxy",
    "failover",
    "autoFailover",
    "settings.advanced.failover.title",
    "settings.advanced.failover.description",
  ),
  inSection(
    "proxy",
    "failover",
    "failoverQueue",
    "proxy.failoverQueue.title",
    "proxy.failoverQueue.description",
  ),
  inSection(
    "proxy",
    "failover",
    "showFailoverToggle",
    "settings.advanced.proxy.enableFailoverToggle",
    "settings.advanced.proxy.enableFailoverToggleDescription",
  ),
  inSection(
    "proxy",
    "routing",
    "routingRules",
    "proxyTools.routing.title",
    "proxyTools.routing.subtitle",
  ),
  inSection(
    "proxy",
    "routing",
    "routingSimulator",
    "proxyTools.simulator.title",
    "proxyTools.simulator.description",
  ),
  inSection(
    "proxy",
    "trafficTools",
    "trafficTools",
    "proxyTools.title",
    "proxyTools.subtitle",
  ),
  inSection(
    "proxy",
    "trafficTools",
    "otelExport",
    "proxyTools.otel.title",
    "proxyTools.otel.description",
  ),
  inSection(
    "proxy",
    "trafficTools",
    "secretScan",
    "proxyTools.secretScan.title",
    "proxyTools.secretScan.description",
  ),
  inSection(
    "proxy",
    "remoteAccess",
    "clientKeys",
    "proxy.remote.keys.title",
    "proxy.remote.keys.description",
  ),
  inSection(
    "proxy",
    "remoteAccess",
    "webDashboard",
    "proxy.remote.dashboard.title",
    "proxy.remote.dashboard.description",
  ),
  inSection(
    "proxy",
    "remoteAccess",
    "pairPhone",
    "proxy.remote.pair.title",
    "proxy.remote.pair.description",
  ),
  inSection(
    "proxy",
    "hooks",
    "providerHooks",
    "proxyTools.hooks.title",
    "proxyTools.hooks.subtitle",
  ),
  inSection(
    "proxy",
    "rectifier",
    "rectifier",
    "settings.advanced.rectifier.title",
    "settings.advanced.rectifier.description",
  ),
  inSection(
    "proxy",
    "rectifier",
    "bedrockOptimizer",
    "settings.advanced.optimizer.title",
    "settings.advanced.optimizer.description",
  ),
  inSection(
    "proxy",
    "globalProxy",
    "globalProxy",
    "settings.advanced.globalProxy.title",
    "settings.advanced.globalProxy.description",
  ),

  // Auth
  {
    id: "authCenter",
    tab: "auth",
    labelKey: "settings.authCenter.title",
    descriptionKey: "settings.authCenter.description",
  },
  {
    id: "githubCopilot",
    tab: "auth",
    labelKey: "copilot.authSection",
    descriptionKey: "settings.authCenter.copilotDescription",
    anchor: "authCenter",
  },
  {
    id: "chatgptAccounts",
    tab: "auth",
    labelKey: "codexOauth.loginWithChatGPT",
    descriptionKey: "settings.authCenter.codexOauthDescription",
    anchor: "authCenter",
  },

  // Advanced
  inSection(
    "advanced",
    "directory",
    "configDirectories",
    "settings.advanced.configDir.title",
    "settings.advanced.configDir.description",
  ),
  inSection(
    "advanced",
    "directory",
    "appConfigDir",
    "settings.appConfigDir",
    "settings.appConfigDirDescription",
  ),
  ...(
    [
      ["claudeConfigDir", "claude"],
      ["codexConfigDir", "codex"],
      ["geminiConfigDir", "gemini"],
      ["grokConfigDir", "grok"],
      ["opencodeConfigDir", "opencode"],
      ["openclawConfigDir", "openclaw"],
      ["hermesConfigDir", "hermes"],
    ] as const
  ).map(([key]) =>
    inSection(
      "advanced",
      "directory",
      key,
      `settings.${key}`,
      `settings.${key}Description`,
    ),
  ),
  inSection(
    "advanced",
    "data",
    "dataManagement",
    "settings.advanced.data.title",
    "settings.advanced.data.description",
  ),
  inSection(
    "advanced",
    "data",
    "sqlImportExport",
    "settings.importExport",
    "settings.importExportHint",
  ),
  inSection(
    "advanced",
    "data",
    "exportIncludeSecrets",
    "settings.exportIncludeSecrets",
    undefined,
    "sqlImportExport",
  ),
  inSection(
    "advanced",
    "data",
    "secureStorage",
    "settings.secureStorage.title",
    "settings.secureStorage.description",
  ),
  inSection(
    "advanced",
    "data",
    "sessionSearchIndex",
    "settings.sessionSearch.title",
    "settings.sessionSearch.description",
  ),
  inSection(
    "advanced",
    "extensions",
    "mcpRegistryUrl",
    "settings.extensions.registry.title",
    "settings.extensions.registry.description",
  ),
  inSection(
    "advanced",
    "extensions",
    "plugins",
    "settings.extensions.plugins.title",
    "settings.extensions.plugins.description",
  ),
  inSection(
    "advanced",
    "extensions",
    "plugins-catalog",
    "settings.extensions.plugins.catalog.title",
    "settings.extensions.plugins.catalog.description",
  ),
  inSection(
    "advanced",
    "extensions",
    "rollback",
    "settings.extensions.rollback.title",
    "settings.extensions.rollback.description",
  ),
  inSection(
    "advanced",
    "backup",
    "backupRestore",
    "settings.advanced.backup.title",
    "settings.advanced.backup.description",
  ),
  inSection(
    "advanced",
    "backup",
    "backupInterval",
    "settings.backupManager.intervalLabel",
    "settings.backupManager.description",
  ),
  inSection(
    "advanced",
    "backup",
    "backupRetention",
    "settings.backupManager.retainLabel",
    "settings.backupManager.description",
  ),
  inSection("advanced", "trash", "trash", "trash.title", "trash.description"),
  inSection(
    "advanced",
    "cloudSync",
    "cloudSync",
    "settings.advanced.cloudSync.title",
    "settings.advanced.cloudSync.description",
  ),
  inSection(
    "advanced",
    "cloudSync",
    "webdavSync",
    "settings.webdavSync.title",
    "settings.webdavSync.description",
  ),
  inSection(
    "advanced",
    "cloudSync",
    "s3Sync",
    "settings.s3Sync.enabled",
    "settings.s3Sync.enabledHint",
  ),
  inSection(
    "advanced",
    "cloudSync",
    "syncEncryption",
    "settings.syncEncryption.title",
    "settings.syncEncryption.description",
  ),
  inSection(
    "advanced",
    "cloudSync",
    "folderSync",
    "teamSync.folder.title",
    "teamSync.folder.description",
  ),
  inSection(
    "advanced",
    "teams",
    "teamBundles",
    "teamSync.team.title",
    "teamSync.team.subtitle",
  ),
  inSection(
    "advanced",
    "teams",
    "teamPolicy",
    "teamSync.policy.title",
    "teamSync.policy.description",
  ),
  inSection(
    "advanced",
    "teams",
    "teamSigning",
    "teamSync.signing.title",
    "teamSync.signing.description",
  ),
  inSection(
    "advanced",
    "configRepo",
    "gitExport",
    "teamSync.git.title",
    "teamSync.git.subtitle",
  ),
  inSection(
    "advanced",
    "connectivityCheck",
    "connectivityCheck",
    "settings.advanced.connectivityCheck.title",
    "settings.advanced.connectivityCheck.description",
  ),
  inSection(
    "advanced",
    "logConfig",
    "logging",
    "settings.advanced.logConfig.title",
    "settings.advanced.logConfig.description",
  ),

  // Usage
  {
    id: "usageDashboard",
    tab: "usage",
    labelKey: "usage.title",
    descriptionKey: "usage.subtitle",
  },
  {
    id: "budgets",
    tab: "usage",
    section: "budgets",
    labelKey: "usage.budgets.title",
    descriptionKey: "usage.budgets.subtitle",
  },
  {
    id: "planQuotas",
    tab: "usage",
    section: "quotas",
    labelKey: "usage.quotas.title",
    descriptionKey: "usage.quotas.subtitle",
  },
  {
    id: "alerts",
    tab: "usage",
    section: "alerts",
    labelKey: "usage.alerts.title",
    descriptionKey: "usage.alerts.subtitle",
  },
  {
    id: "logRetention",
    tab: "usage",
    section: "storage",
    labelKey: "usage.storage.title",
    descriptionKey: "usage.storage.subtitle",
  },
  {
    id: "modelPricing",
    tab: "usage",
    section: "pricing",
    labelKey: "usage.modelPricing",
    descriptionKey: "usage.modelPricingDesc",
  },

  // About
  {
    id: "updates",
    tab: "about",
    labelKey: "settings.checkForUpdates",
    descriptionKey: "settings.aboutHint",
  },
  {
    id: "updateChannel",
    tab: "about",
    labelKey: "settings.updateChannel.label",
    descriptionKey: "settings.updateChannel.betaHint",
  },
  {
    id: "toolInstall",
    tab: "about",
    labelKey: "settings.localEnvCheck",
    descriptionKey: "settings.oneClickInstallHint",
  },
];

/** Accordion titles, for the "Tab › Section" breadcrumb. */
export const SETTINGS_SECTION_LABEL_KEYS: Record<string, string> = {
  proxy: "settings.advanced.proxy.title",
  failover: "settings.advanced.failover.title",
  routing: "proxyTools.routing.title",
  trafficTools: "proxyTools.title",
  hooks: "proxyTools.hooks.title",
  remoteAccess: "proxy.remote.title",
  rectifier: "settings.advanced.rectifier.title",
  globalProxy: "settings.advanced.globalProxy.title",
  directory: "settings.advanced.configDir.title",
  data: "settings.advanced.data.title",
  backup: "settings.advanced.backup.title",
  trash: "trash.title",
  cloudSync: "settings.advanced.cloudSync.title",
  teams: "teamSync.team.title",
  configRepo: "teamSync.git.title",
  connectivityCheck: "settings.advanced.connectivityCheck.title",
  logConfig: "settings.advanced.logConfig.title",
  extensions: "settings.extensions.title",
  budgets: "usage.budgets.title",
  quotas: "usage.quotas.title",
  alerts: "usage.alerts.title",
  storage: "usage.storage.title",
  pricing: "usage.modelPricing",
};

export function findSetting(id: string): SettingEntry | undefined {
  return SETTINGS_REGISTRY.find((entry) => entry.id === id);
}

/** Lower-case, accents removed, so "parametres" finds "Paramètres". */
export function normalizeSearchText(text: string): string {
  return text.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

export interface SettingSearchResult {
  entry: SettingEntry;
  label: string;
  description?: string;
  /** "Tab › Section" breadcrumb. */
  path: string;
}

/**
 * Settings whose label, description or location contain every word of
 * `query` (in the current language, via `t`). Label matches rank first.
 */
export function searchSettings(
  query: string,
  t: (key: string) => string,
  sectionLabel: (entry: SettingEntry) => string | undefined = (entry) =>
    entry.section && SETTINGS_SECTION_LABEL_KEYS[entry.section]
      ? t(SETTINGS_SECTION_LABEL_KEYS[entry.section])
      : undefined,
): SettingSearchResult[] {
  const terms = normalizeSearchText(query).split(/\s+/).filter(Boolean);
  if (terms.length === 0) return [];
  const scored: Array<{ result: SettingSearchResult; score: number }> = [];
  for (const entry of SETTINGS_REGISTRY) {
    const label = t(entry.labelKey);
    const description = entry.descriptionKey
      ? t(entry.descriptionKey)
      : undefined;
    const tabLabel = t(SETTINGS_TAB_LABEL_KEYS[entry.tab]);
    const section = sectionLabel(entry);
    const path = [tabLabel, section].filter(Boolean).join(" › ");
    const normLabel = normalizeSearchText(label);
    const haystack = normalizeSearchText(
      [label, description ?? "", path, entry.id].join("\n"),
    );
    if (!terms.every((term) => haystack.includes(term))) continue;
    const score = terms.every((term) => normLabel.includes(term))
      ? normLabel.startsWith(terms[0])
        ? 0
        : 1
      : 2;
    scored.push({ result: { entry, label, description, path }, score });
  }
  return scored.sort((a, b) => a.score - b.score).map((item) => item.result);
}
