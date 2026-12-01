/**
 * One registry of the supported apps (CCS-1210). Every per-app list in the
 * frontend (switcher order, visibility defaults, capability checks, config
 * directories) is derived from `APP_REGISTRY`, so adding an app means one
 * entry here plus the `AppId` type.
 *
 * Kept free of React and icon imports: it is part of the startup chunk.
 */
import type { AppId } from "@/lib/api/types";
import type { VisibleApps } from "@/types";

export interface AppCapabilities {
  /** Sessions view. */
  sessions: boolean;
  /** Skills panels. */
  skills: boolean;
  /** MCP panels. */
  mcp: boolean;
  /** "Open terminal" action on provider cards. */
  terminal: boolean;
  /** Providers live in an additive config and can be removed from it. */
  removeFromConfig: boolean;
  /** "Set as default" action: a default model, or a plain switch. */
  setAsDefault: "model" | "switch" | null;
  /** Oh-My-OpenCode plugins. */
  omo: boolean;
}

/** Settings form fields that hold an app's config directory override. */
export type AppSettingsDirField =
  | "claudeConfigDir"
  | "codexConfigDir"
  | "geminiConfigDir"
  | "grokConfigDir"
  | "opencodeConfigDir"
  | "openclawConfigDir"
  | "hermesConfigDir";

export interface AppRegistryEntry {
  /** Position in the app switcher and every app list. */
  order: number;
  /** Display name (product names are not translated). */
  label: string;
  /** i18n key of the app's name. */
  nameKey: string;
  /** Icon name for `ProviderIcon`. */
  iconName: string;
  capabilities: AppCapabilities;
  /** Default config folder relative to the home directory. */
  defaultDir?: string;
  /** Settings field of the config directory override. */
  settingsDirField?: AppSettingsDirField;
  /** App whose providers, sessions and skills this app shares. */
  sharesFeaturesWith?: AppId;
}

const BASE: AppCapabilities = {
  sessions: true,
  skills: true,
  mcp: true,
  terminal: false,
  removeFromConfig: false,
  setAsDefault: null,
  omo: false,
};

export const APP_REGISTRY: Record<AppId, AppRegistryEntry> = {
  claude: {
    order: 0,
    label: "Claude Code",
    nameKey: "apps.claudeCode",
    iconName: "claude",
    capabilities: { ...BASE, terminal: true },
    defaultDir: ".claude",
    settingsDirField: "claudeConfigDir",
  },
  "claude-desktop": {
    order: 1,
    label: "Claude Desktop",
    nameKey: "apps.claudeDesktop",
    iconName: "claude",
    capabilities: BASE,
    sharesFeaturesWith: "claude",
  },
  codex: {
    order: 2,
    label: "Codex",
    nameKey: "apps.codex",
    iconName: "openai",
    capabilities: { ...BASE, terminal: true },
    defaultDir: ".codex",
    settingsDirField: "codexConfigDir",
  },
  gemini: {
    order: 3,
    label: "Gemini",
    nameKey: "apps.gemini",
    iconName: "gemini",
    capabilities: { ...BASE, terminal: true },
    defaultDir: ".gemini",
    settingsDirField: "geminiConfigDir",
  },
  grokbuild: {
    order: 4,
    label: "Grok Build",
    nameKey: "apps.grokbuild",
    iconName: "grok",
    capabilities: BASE,
    defaultDir: ".grok",
    settingsDirField: "grokConfigDir",
  },
  opencode: {
    order: 5,
    label: "OpenCode",
    nameKey: "apps.opencode",
    iconName: "opencode",
    capabilities: { ...BASE, removeFromConfig: true, omo: true },
    defaultDir: ".config/opencode",
    settingsDirField: "opencodeConfigDir",
  },
  openclaw: {
    order: 6,
    label: "OpenClaw",
    nameKey: "apps.openclaw",
    iconName: "openclaw",
    capabilities: {
      ...BASE,
      skills: false,
      mcp: false,
      removeFromConfig: true,
      setAsDefault: "model",
    },
    defaultDir: ".openclaw",
    settingsDirField: "openclawConfigDir",
  },
  hermes: {
    order: 7,
    label: "Hermes",
    nameKey: "apps.hermes",
    iconName: "hermes",
    capabilities: { ...BASE, removeFromConfig: true, setAsDefault: "switch" },
    defaultDir: ".hermes",
    settingsDirField: "hermesConfigDir",
  },
};

/** Every app, in switcher order. */
export const APP_ORDER: AppId[] = (Object.keys(APP_REGISTRY) as AppId[]).sort(
  (a, b) => APP_REGISTRY[a].order - APP_REGISTRY[b].order,
);

export function isAppId(value: unknown): value is AppId {
  return typeof value === "string" && value in APP_REGISTRY;
}

export function appsWith(capability: keyof AppCapabilities): AppId[] {
  return APP_ORDER.filter(
    (app) => !!APP_REGISTRY[app].capabilities[capability],
  );
}

export function appHas(app: AppId, capability: keyof AppCapabilities): boolean {
  return !!APP_REGISTRY[app].capabilities[capability];
}

/** The app whose shared features (sessions, skills, MCP) an app uses. */
export function featureAppOf(app: AppId): AppId {
  return APP_REGISTRY[app].sharesFeaturesWith ?? app;
}

/** Visibility map with every app shown. */
export const ALL_APPS_VISIBLE: VisibleApps = Object.fromEntries(
  APP_ORDER.map((app) => [app, true]),
) as unknown as VisibleApps;

/** Apps with their own config directory. */
export type DirectoryAppId = Exclude<AppId, "claude-desktop">;
export const DIRECTORY_APPS = APP_ORDER.filter(
  (app) => APP_REGISTRY[app].defaultDir !== undefined,
) as DirectoryAppId[];
