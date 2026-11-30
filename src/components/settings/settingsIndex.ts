import type { TFunction } from "i18next";

/**
 * Searchable, deep-linkable settings (CCS-736). Every entry's `id` is the
 * `data-settings-anchor` of its element in the settings page; `section`
 * is the accordion item that must be open for it to be visible.
 */
export type SettingsTab =
  | "general"
  | "proxy"
  | "auth"
  | "advanced"
  | "usage"
  | "about";

export interface SettingsEntry {
  id: string;
  tab: SettingsTab;
  /** Accordion item that contains the setting. */
  section?: string;
  labelKey: string;
  /** Extra i18n keys whose text also matches (descriptions). */
  keywordKeys?: string[];
  /** Only rendered on some platforms or states. */
  conditional?: boolean;
}

export const SETTINGS_INDEX: readonly SettingsEntry[] = [
  // ---- general ---------------------------------------------------------------
  {
    id: "language",
    tab: "general",
    labelKey: "settings.language",
    keywordKeys: ["settings.languageHint"],
  },
  {
    id: "theme",
    tab: "general",
    labelKey: "settings.theme",
    keywordKeys: ["settings.themeHint"],
  },
  {
    id: "density",
    tab: "general",
    labelKey: "settings.density",
    keywordKeys: ["settings.densityHint"],
  },
  {
    id: "accent",
    tab: "general",
    labelKey: "settings.accent",
    keywordKeys: ["settings.accentHint"],
  },
  {
    id: "highContrast",
    tab: "general",
    labelKey: "settings.highContrast",
    keywordKeys: ["settings.highContrastHint"],
  },
  {
    id: "fontScale",
    tab: "general",
    labelKey: "settings.fontScale",
    keywordKeys: ["settings.fontScaleHint"],
  },
  {
    id: "reducedMotion",
    tab: "general",
    labelKey: "settings.reducedMotion",
    keywordKeys: ["settings.reducedMotionHint"],
  },
  {
    id: "appVisibility",
    tab: "general",
    labelKey: "settings.appVisibility.title",
    keywordKeys: ["settings.appVisibility.description"],
  },
  {
    id: "showProfileSwitcher",
    tab: "general",
    labelKey: "settings.appVisibility.showProfileSwitcher",
    keywordKeys: ["settings.appVisibility.showProfileSwitcherDescription"],
  },
  {
    id: "skillStorage",
    tab: "general",
    labelKey: "settings.skillStorage.title",
    keywordKeys: ["settings.skillStorage.description"],
  },
  {
    id: "skillSync",
    tab: "general",
    labelKey: "settings.skillSync.title",
    keywordKeys: ["settings.skillSync.description"],
  },
  { id: "codexAuth", tab: "general", labelKey: "settings.codexAuth" },
  {
    id: "preserveCodexOfficialAuth",
    tab: "general",
    labelKey: "settings.preserveCodexOfficialAuthOnSwitch",
    keywordKeys: ["settings.preserveCodexOfficialAuthOnSwitchDescription"],
  },
  {
    id: "unifyCodexSessionHistory",
    tab: "general",
    labelKey: "settings.unifyCodexSessionHistory",
    keywordKeys: ["settings.unifyCodexSessionHistoryDescription"],
  },
  { id: "windowBehavior", tab: "general", labelKey: "settings.windowBehavior" },
  {
    id: "launchOnStartup",
    tab: "general",
    labelKey: "settings.launchOnStartup",
    keywordKeys: ["settings.launchOnStartupDescription"],
  },
  {
    id: "silentStartup",
    tab: "general",
    labelKey: "settings.silentStartup",
    keywordKeys: ["settings.silentStartupDescription"],
    // Shown only while launch on startup is on.
    conditional: true,
  },
  {
    id: "enableClaudePluginIntegration",
    tab: "general",
    labelKey: "settings.enableClaudePluginIntegration",
    keywordKeys: ["settings.enableClaudePluginIntegrationDescription"],
  },
  {
    id: "skipClaudeOnboarding",
    tab: "general",
    labelKey: "settings.skipClaudeOnboarding",
    keywordKeys: ["settings.skipClaudeOnboardingDescription"],
  },
  {
    id: "minimizeToTray",
    tab: "general",
    labelKey: "settings.minimizeToTray",
    keywordKeys: ["settings.minimizeToTrayDescription"],
  },
  {
    id: "useAppWindowControls",
    tab: "general",
    labelKey: "settings.useAppWindowControls",
    keywordKeys: ["settings.useAppWindowControlsDescription"],
    // Linux only.
    conditional: true,
  },
  {
    id: "terminal",
    tab: "general",
    labelKey: "settings.terminal.title",
    keywordKeys: ["settings.terminal.description"],
  },
  {
    id: "miniSwitcherHotkey",
    tab: "general",
    labelKey: "settings.miniSwitcher.title",
    keywordKeys: [
      "settings.miniSwitcher.description",
      "settings.miniSwitcher.keywords",
    ],
  },
  {
    id: "notifications",
    tab: "general",
    labelKey: "settings.desktopNotifications.title",
    keywordKeys: ["settings.desktopNotifications.description"],
  },
  {
    id: "notifications-failoverSwitch",
    tab: "general",
    labelKey: "settings.desktopNotifications.failoverSwitch",
    keywordKeys: ["settings.desktopNotifications.title"],
  },
  {
    id: "notifications-breakerOpen",
    tab: "general",
    labelKey: "settings.desktopNotifications.breakerOpen",
    keywordKeys: ["settings.desktopNotifications.title"],
  },
  {
    id: "notifications-quotaNearLimit",
    tab: "general",
    labelKey: "settings.desktopNotifications.quotaNearLimit",
    keywordKeys: ["settings.desktopNotifications.title"],
  },
  {
    id: "notifications-syncConflict",
    tab: "general",
    labelKey: "settings.desktopNotifications.syncConflict",
    keywordKeys: ["settings.desktopNotifications.title"],
  },
  {
    id: "notifications-updateAvailable",
    tab: "general",
    labelKey: "settings.desktopNotifications.updateAvailable",
    keywordKeys: ["settings.desktopNotifications.title"],
  },
  {
    id: "notifications-switchFailed",
    tab: "general",
    labelKey: "settings.desktopNotifications.switchFailed",
    keywordKeys: ["settings.desktopNotifications.title"],
  },
  // ---- proxy -----------------------------------------------------------------
  {
    id: "proxy",
    tab: "proxy",
    section: "proxy",
    labelKey: "settings.advanced.proxy.title",
    keywordKeys: ["settings.advanced.proxy.description"],
  },
  {
    id: "failover",
    tab: "proxy",
    section: "failover",
    labelKey: "settings.advanced.failover.title",
    keywordKeys: ["settings.advanced.failover.description"],
  },
  {
    id: "enableFailoverToggle",
    tab: "proxy",
    section: "failover",
    labelKey: "settings.advanced.proxy.enableFailoverToggle",
    keywordKeys: ["settings.advanced.proxy.enableFailoverToggleDescription"],
  },
  {
    id: "activeHealthProbe",
    tab: "proxy",
    section: "failover",
    labelKey: "settings.advanced.proxy.activeHealthProbe",
    keywordKeys: ["settings.advanced.proxy.activeHealthProbeDescription"],
  },
  {
    id: "inspector",
    tab: "proxy",
    section: "inspector",
    labelKey: "proxy.inspector.title",
    keywordKeys: ["proxy.inspector.subtitle"],
  },
  {
    id: "inboundKeys",
    tab: "proxy",
    section: "inboundKeys",
    labelKey: "proxy.inboundKeys.title",
    keywordKeys: ["proxy.inboundKeys.description"],
  },
  {
    id: "observability",
    tab: "proxy",
    section: "observability",
    labelKey: "proxy.observability.title",
    keywordKeys: ["proxy.observability.description"],
  },
  {
    id: "proxyMetrics",
    tab: "proxy",
    section: "observability",
    labelKey: "proxy.observability.metrics",
  },
  {
    id: "otelExport",
    tab: "proxy",
    section: "observability",
    labelKey: "proxy.observability.otel",
  },
  {
    id: "otelEndpoint",
    tab: "proxy",
    section: "observability",
    labelKey: "proxy.observability.otelEndpoint",
  },
  {
    id: "otelCaptureContent",
    tab: "proxy",
    section: "observability",
    labelKey: "proxy.observability.otelCaptureContent",
  },
  {
    id: "rectifier",
    tab: "proxy",
    section: "rectifier",
    labelKey: "settings.advanced.rectifier.title",
    keywordKeys: ["settings.advanced.rectifier.description"],
  },
  {
    id: "globalProxy",
    tab: "proxy",
    section: "globalProxy",
    labelKey: "settings.advanced.globalProxy.title",
    keywordKeys: ["settings.advanced.globalProxy.description"],
  },
  // ---- auth ------------------------------------------------------------------
  {
    id: "authCenter",
    tab: "auth",
    labelKey: "settings.authCenter.title",
    keywordKeys: ["settings.authCenter.description"],
  },
  // ---- advanced --------------------------------------------------------------
  {
    id: "configDir",
    tab: "advanced",
    section: "directory",
    labelKey: "settings.advanced.configDir.title",
    keywordKeys: ["settings.advanced.configDir.description"],
  },
  {
    id: "data",
    tab: "advanced",
    section: "data",
    labelKey: "settings.advanced.data.title",
    keywordKeys: ["settings.advanced.data.description"],
  },
  {
    id: "backup",
    tab: "advanced",
    section: "backup",
    labelKey: "settings.advanced.backup.title",
    keywordKeys: ["settings.advanced.backup.description"],
  },
  {
    id: "configLifecycle",
    tab: "advanced",
    section: "configLifecycle",
    labelKey: "settings.lifecycle.title",
    keywordKeys: ["settings.lifecycle.description"],
  },
  {
    id: "switchPreview",
    tab: "advanced",
    section: "configLifecycle",
    labelKey: "settings.lifecycle.switchPreview",
    keywordKeys: ["settings.lifecycle.switchPreviewHint"],
  },
  {
    id: "switchHistory",
    tab: "advanced",
    section: "configLifecycle",
    labelKey: "settings.lifecycle.history",
    keywordKeys: ["settings.lifecycle.historyHint"],
  },
  {
    id: "projectBindings",
    tab: "advanced",
    section: "configLifecycle",
    labelKey: "settings.lifecycle.projects",
    keywordKeys: ["settings.lifecycle.projectsHint"],
  },
  {
    id: "mcpHealthInterval",
    tab: "advanced",
    section: "configLifecycle",
    labelKey: "settings.lifecycle.mcpHealth",
  },
  {
    id: "teamBundles",
    tab: "advanced",
    section: "configLifecycle",
    labelKey: "settings.lifecycle.bundles",
  },
  {
    id: "backupRemoteUpload",
    tab: "advanced",
    section: "backup",
    labelKey: "settings.backupSchedule.remoteUpload",
    keywordKeys: ["settings.backupSchedule.remoteUploadHint"],
  },
  {
    id: "presetPacks",
    tab: "advanced",
    section: "presetPacks",
    labelKey: "packs.title",
    keywordKeys: ["packs.description"],
  },
  {
    id: "cloudSync",
    tab: "advanced",
    section: "cloudSync",
    labelKey: "settings.advanced.cloudSync.title",
    keywordKeys: ["settings.advanced.cloudSync.description"],
  },
  {
    id: "connectivityCheck",
    tab: "advanced",
    section: "connectivityCheck",
    labelKey: "settings.advanced.connectivityCheck.title",
    keywordKeys: ["settings.advanced.connectivityCheck.description"],
  },
  {
    id: "logConfig",
    tab: "advanced",
    section: "logConfig",
    labelKey: "settings.advanced.logConfig.title",
    keywordKeys: ["settings.advanced.logConfig.description"],
  },
  // ---- usage / about ---------------------------------------------------------
  { id: "usage", tab: "usage", labelKey: "usage.title" },
  { id: "about", tab: "about", labelKey: "common.about" },
];

const byId = new Map(SETTINGS_INDEX.map((entry) => [entry.id, entry]));

export const getSettingsEntry = (id: string) => byId.get(id);

const normalize = (text: string) =>
  text.normalize("NFKC").toLowerCase().replace(/\s+/g, " ").trim();

/**
 * Settings whose label (or description) contains every word of the query,
 * in the current language or in English; label matches come first.
 */
export function searchSettings(
  query: string,
  t: TFunction,
  tFallback?: TFunction,
): SettingsEntry[] {
  const needle = normalize(query);
  if (!needle) return [];
  const words = needle.split(" ");
  const scored: Array<[number, SettingsEntry]> = [];
  for (const entry of SETTINGS_INDEX) {
    const labels = [t(entry.labelKey), tFallback?.(entry.labelKey)]
      .filter((x): x is string => Boolean(x))
      .map(normalize);
    const extras = (entry.keywordKeys ?? [])
      .flatMap((key) => [t(key), tFallback?.(key)])
      .filter((x): x is string => Boolean(x))
      .map(normalize);
    const labelHit = labels.some((label) => label.includes(needle));
    const wordsHit = words.every((word) =>
      [...labels, ...extras].some((text) => text.includes(word)),
    );
    if (labelHit) scored.push([0, entry]);
    else if (wordsHit) scored.push([1, entry]);
  }
  return scored.sort((a, b) => a[0] - b[0]).map(([, entry]) => entry);
}

/** Deep link to a setting, handled by App (`#settings/<id>`). */
export const settingsHash = (id: string) => `#settings/${id}`;

export const parseSettingsHash = (hash: string): string | null => {
  const match = /^#settings\/([\w-]+)$/.exec(hash);
  return match && byId.has(match[1]) ? match[1] : null;
};
