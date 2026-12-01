import type { TFunction } from "i18next";
import type { AppId } from "@/lib/api";
import type { Profile, ProfileScope } from "@/lib/api/profiles";
import type { View } from "@/components/app/types";
import { getSkillsPageHeaderActions } from "@/components/skills/skillsPageHeader";
import type { ShortcutId } from "@/lib/shortcuts";
import type { PaletteHost } from "./types";
import { SETTINGS_INDEX } from "@/components/settings/settingsIndex";

export type PaletteGroup =
  | "actions"
  | "navigation"
  | "apps"
  | "providers"
  | "profiles"
  | "proxy"
  | "settings"
  | "help";

export const PALETTE_GROUP_ORDER: readonly PaletteGroup[] = [
  "actions",
  "providers",
  "apps",
  "navigation",
  "proxy",
  "profiles",
  "settings",
  "help",
];

export interface PaletteAction {
  id: string;
  group: PaletteGroup;
  label: string;
  /** Extra words that match the action (English ids, app names, …). */
  keywords?: string[];
  /** Registered shortcut shown next to the label. */
  shortcut?: ShortcutId;
  /** Marks the current state (active provider, enabled takeover, …). */
  active?: boolean;
  /** Listed only when the query matches (e.g. individual settings). */
  searchOnly?: boolean;
  run: () => void;
}

export interface ProxyPaletteState {
  isRunning: boolean;
  takeoverEnabled: boolean;
  setTakeover: (enabled: boolean) => void;
  startServer: () => void;
  stopServer: () => void;
}

export interface ProfilePaletteState {
  scope: ProfileScope | undefined;
  profiles: Profile[];
  currentId: string | null;
  apply: (id: string) => void;
}

export const APP_ORDER: readonly AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

/** Apps whose live config the local proxy can take over. */
export const TAKEOVER_APPS: readonly AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
];

export const SETTINGS_TABS = [
  { tab: "general", labelKey: "settings.tabGeneral" },
  { tab: "proxy", labelKey: "settings.tabProxy" },
  { tab: "auth", labelKey: "settings.tabAuth" },
  { tab: "advanced", labelKey: "settings.tabAdvanced" },
  { tab: "usage", labelKey: "usage.title" },
  { tab: "about", labelKey: "common.about" },
] as const;

interface ViewEntry {
  view: View;
  label: (t: TFunction, host: PaletteHost) => string;
  available: (host: PaletteHost) => boolean;
}

const isOpenClaw = (h: PaletteHost) => h.activeApp === "openclaw";
const isHermes = (h: PaletteHost) => h.activeApp === "hermes";

/** Every routable view and when the header offers it for the active app. */
export const VIEW_ENTRIES: readonly ViewEntry[] = [
  {
    view: "providers",
    label: (t) => t("palette.viewProviders"),
    available: () => true,
  },
  {
    view: "settings",
    label: (t) => t("settings.title"),
    available: () => true,
  },
  {
    view: "prompts",
    label: (t) => t("prompts.manage"),
    available: (h) => !isOpenClaw(h) && !isHermes(h),
  },
  {
    view: "skills",
    label: (t) => t("skills.manage"),
    available: (h) => h.hasSkillsSupport,
  },
  {
    view: "skillsDiscovery",
    label: (t) => t("skills.discover"),
    available: (h) => h.hasSkillsSupport,
  },
  { view: "mcp", label: (t) => t("mcp.title"), available: () => true },
  {
    view: "universal",
    label: (t) => t("universalProvider.title"),
    available: () => true,
  },
  {
    view: "sessions",
    label: (t) => t("sessionManager.title"),
    available: (h) => h.hasSessionSupport,
  },
  {
    view: "workspace",
    label: (t) => t("workspace.title"),
    available: isOpenClaw,
  },
  {
    view: "openclawEnv",
    label: (t) => t("openclaw.env.title"),
    available: isOpenClaw,
  },
  {
    view: "openclawTools",
    label: (t) => t("openclaw.tools.title"),
    available: isOpenClaw,
  },
  {
    view: "openclawAgents",
    label: (t) => t("openclaw.agents.title"),
    available: isOpenClaw,
  },
  {
    view: "hermesMemory",
    label: (t) => t("hermes.memory.title"),
    available: isHermes,
  },
  {
    view: "health",
    label: (t) => t("healthDashboard.title"),
    available: () => true,
  },
];

/**
 * Builds the palette's command list. Pure so the "every primary action is
 * reachable" check can run without rendering (CCS-725).
 */
export function buildPaletteActions(
  t: TFunction,
  host: PaletteHost,
  proxy?: ProxyPaletteState,
  profiles?: ProfilePaletteState,
  undoLastSwitch?: () => void,
): PaletteAction[] {
  const actions: PaletteAction[] = [];
  const appName = (app: AppId) => t(`apps.${app}`);

  // ---- primary actions (the header toolbars) -------------------------------
  actions.push({
    id: "action.addProvider",
    group: "actions",
    label: t("palette.addProvider", { app: appName(host.activeApp) }),
    keywords: ["add", "new", "provider"],
    run: () => {
      host.navigate("providers");
      host.openAddProvider();
    },
  });
  if (VIEW_ENTRIES.find((v) => v.view === "prompts")!.available(host)) {
    actions.push({
      id: "action.addPrompt",
      group: "actions",
      label: t("prompts.add"),
      keywords: ["add", "prompt"],
      run: () =>
        host.runPanelAction("prompts", (r) =>
          r.promptPanelRef.current?.openAdd(),
        ),
    });
  }
  actions.push(
    {
      id: "action.addMcp",
      group: "actions",
      label: t("mcp.addMcp"),
      keywords: ["add", "mcp", "server"],
      run: () =>
        host.runPanelAction("mcp", (r) => r.mcpPanelRef.current?.openAdd()),
    },
    {
      id: "action.importMcp",
      group: "actions",
      label: t("mcp.importExisting"),
      keywords: ["import", "mcp"],
      run: () =>
        host.runPanelAction("mcp", (r) => r.mcpPanelRef.current?.openImport()),
    },
  );
  if (host.hasSkillsSupport) {
    actions.push(
      {
        id: "action.importSkills",
        group: "actions",
        label: t("skills.import"),
        keywords: ["import", "skills"],
        run: () =>
          host.runPanelAction("skills", (r) =>
            r.unifiedSkillsPanelRef.current?.openImport(),
          ),
      },
      {
        id: "action.installSkillZip",
        group: "actions",
        label: t("skills.installFromZip.button"),
        keywords: ["zip", "install", "skills"],
        run: () =>
          host.runPanelAction("skills", (r) =>
            r.unifiedSkillsPanelRef.current?.openInstallFromZip(),
          ),
      },
      {
        id: "action.restoreSkills",
        group: "actions",
        label: t("skills.restoreFromBackup.button"),
        keywords: ["restore", "backup", "skills"],
        run: () =>
          host.runPanelAction("skills", (r) =>
            r.unifiedSkillsPanelRef.current?.openRestoreFromBackup(),
          ),
      },
      ...getSkillsPageHeaderActions("repos").map(
        ({ key, labelKey, execute }): PaletteAction => ({
          id: `action.skillsDiscovery.${key}`,
          group: "actions",
          label: t(labelKey),
          keywords: ["skills", "repo"],
          run: () =>
            host.runPanelAction("skillsDiscovery", (r) =>
              execute(r.skillsPageRef.current),
            ),
        }),
      ),
    );
  }

  // ---- providers of the active app -----------------------------------------
  const providers = Object.values(host.providers).sort(
    (a, b) => (a.sortIndex ?? 0) - (b.sortIndex ?? 0),
  );
  for (const provider of providers) {
    actions.push({
      id: `provider.${provider.id}`,
      group: "providers",
      label: t("palette.switchProvider", { name: provider.name }),
      keywords: [provider.name, provider.notes ?? "", "switch", "provider"],
      active: provider.id === host.currentProviderId,
      run: () => void host.switchProvider(provider),
    });
  }
  // CCS-1305: undo the latest switch (any app, any entry point).
  if (undoLastSwitch) {
    actions.push({
      id: "provider.undoLastSwitch",
      group: "providers",
      label: t("palette.undoLastSwitch"),
      keywords: ["undo", "revert", "switch", "provider"],
      run: undoLastSwitch,
    });
  }

  // ---- apps -----------------------------------------------------------------
  for (const app of APP_ORDER) {
    if (!host.visibleApps[app]) continue;
    actions.push({
      id: `app.${app}`,
      group: "apps",
      label: t("palette.switchApp", { app: appName(app) }),
      keywords: [app, "app"],
      active: app === host.activeApp,
      run: () => {
        host.setActiveApp(app);
        host.navigate("providers");
      },
    });
  }

  // ---- views ----------------------------------------------------------------
  for (const entry of VIEW_ENTRIES) {
    if (!entry.available(host)) continue;
    actions.push({
      id: `view.${entry.view}`,
      group: "navigation",
      label: t("palette.goTo", { page: entry.label(t, host) }),
      keywords: [entry.view, "open", "go"],
      active: entry.view === host.currentView,
      shortcut: entry.view === "settings" ? "settings.open" : undefined,
      run: () =>
        entry.view === "settings"
          ? host.openSettings("general")
          : host.navigate(entry.view),
    });
  }

  // ---- proxy ----------------------------------------------------------------
  if (proxy) {
    if (host.enableLocalProxy && TAKEOVER_APPS.includes(host.activeApp)) {
      actions.push({
        id: "proxy.takeover",
        group: "proxy",
        label: proxy.takeoverEnabled
          ? t("palette.disableTakeover", { app: appName(host.activeApp) })
          : t("palette.enableTakeover", { app: appName(host.activeApp) }),
        keywords: ["proxy", "takeover", "toggle"],
        active: proxy.takeoverEnabled,
        run: () => proxy.setTakeover(!proxy.takeoverEnabled),
      });
    }
    actions.push({
      id: "proxy.server",
      group: "proxy",
      label: proxy.isRunning ? t("palette.stopProxy") : t("palette.startProxy"),
      keywords: ["proxy", "server", "toggle"],
      active: proxy.isRunning,
      run: () => (proxy.isRunning ? proxy.stopServer() : proxy.startServer()),
    });
  }

  // ---- profiles -------------------------------------------------------------
  if (profiles?.scope) {
    for (const profile of profiles.profiles) {
      actions.push({
        id: `profile.${profile.id}`,
        group: "profiles",
        label: t("palette.applyProfile", { name: profile.name }),
        keywords: [profile.name, "profile", "project"],
        active: profile.id === profiles.currentId,
        run: () => profiles.apply(profile.id),
      });
    }
  }

  // ---- settings tabs ----------------------------------------------------------
  for (const { tab, labelKey } of SETTINGS_TABS) {
    actions.push({
      id: `settings.${tab}`,
      group: "settings",
      label: t("palette.openSettingsTab", { tab: t(labelKey) }),
      keywords: ["settings", tab],
      run: () => host.openSettings(tab),
    });
  }

  // ---- individual settings (CCS-736) ----------------------------------------
  for (const entry of SETTINGS_INDEX) {
    const tab = SETTINGS_TABS.find((s) => s.tab === entry.tab);
    actions.push({
      id: `setting.${entry.id}`,
      group: "settings",
      label: t("palette.openSetting", { name: t(entry.labelKey) }),
      keywords: [
        "settings",
        entry.id,
        tab ? t(tab.labelKey) : entry.tab,
        ...(entry.keywordKeys ?? []).map((key) => t(key)),
      ],
      searchOnly: true,
      run: () => host.openSettings(entry.tab, entry.id),
    });
  }

  // ---- help -----------------------------------------------------------------
  actions.push({
    id: "help.shortcuts",
    group: "help",
    label: t("shortcuts.title"),
    keywords: ["keyboard", "shortcuts", "help", "?"],
    shortcut: "cheatSheet.open",
    run: host.openCheatSheet,
  });
  if (host.openOnboarding) {
    actions.push({
      id: "help.onboarding",
      group: "help",
      label: t("onboarding.reopen"),
      keywords: ["setup", "wizard", "onboarding", "welcome", "first run"],
      run: host.openOnboarding,
    });
  }

  return actions;
}

/**
 * Token match: every whitespace-separated word of the query must occur in
 * the label or one of the keywords (case-insensitive).
 */
export function filterPaletteActions(
  actions: readonly PaletteAction[],
  query: string,
): PaletteAction[] {
  const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (tokens.length === 0) return actions.filter((a) => !a.searchOnly);
  return actions.filter((action) => {
    const haystack = [action.label, ...(action.keywords ?? [])]
      .join(" ")
      .toLowerCase();
    return tokens.every((token) => haystack.includes(token));
  });
}
