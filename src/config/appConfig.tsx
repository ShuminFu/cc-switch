import React from "react";
import type { AppId } from "@/lib/api/types";
import {
  ClaudeIcon,
  CodexIcon,
  GeminiIcon,
  OpenClawIcon,
} from "@/components/BrandIcons";
import { ProviderIcon } from "@/components/ProviderIcon";

export interface AppConfig {
  label: string;
  icon: React.ReactNode;
  activeClass: string;
  badgeClass: string;
}

export const APP_IDS: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

export const isAppId = (value: unknown): value is AppId =>
  typeof value === "string" && (APP_IDS as string[]).includes(value);

/**
 * Per-app feature flags. App shell code asks these instead of comparing app
 * ids, so adding an app means adding one entry here.
 */
export interface AppCapabilities {
  /** Providers are written additively into the live config (remove-from-config, unique keys). */
  additive: boolean;
  sessions: boolean;
  skills: boolean;
  prompts: boolean;
  mcp: boolean;
  /** Header shows the local-proxy takeover toggle. */
  proxyTakeover: boolean;
  /** Header shows the failover toggle. */
  failover: boolean;
  /** Header shows the Claude Desktop route toggle instead of the proxy toggle. */
  claudeDesktopRoute: boolean;
  /** Provider list offers OMO / OMO Slim disable actions. */
  omo: boolean;
  openTerminal: boolean;
  /** What "set as default" does on a provider card, if offered. */
  setAsDefault: "defaultModel" | "switch" | null;
  /** Shows the OpenClaw config-health banner. */
  healthBanner: boolean;
  /** Which feature-button set the providers toolbar shows. */
  toolbar: "default" | "openclaw" | "hermes";
  /** App whose prompts/skills/sessions/MCP the feature views use. */
  sharedFeatureApp: AppId;
}

const STANDARD_APP: Omit<AppCapabilities, "sharedFeatureApp"> = {
  additive: false,
  sessions: true,
  skills: true,
  prompts: true,
  mcp: true,
  proxyTakeover: true,
  failover: true,
  claudeDesktopRoute: false,
  omo: false,
  openTerminal: false,
  setAsDefault: null,
  healthBanner: false,
  toolbar: "default",
};

const ADDITIVE_APP: Omit<AppCapabilities, "sharedFeatureApp"> = {
  ...STANDARD_APP,
  additive: true,
  proxyTakeover: false,
  failover: false,
};

export const APP_CAPABILITIES: Record<AppId, AppCapabilities> = {
  claude: { ...STANDARD_APP, openTerminal: true, sharedFeatureApp: "claude" },
  "claude-desktop": {
    ...STANDARD_APP,
    proxyTakeover: false,
    failover: false,
    claudeDesktopRoute: true,
    sharedFeatureApp: "claude",
  },
  codex: { ...STANDARD_APP, sharedFeatureApp: "codex" },
  gemini: { ...STANDARD_APP, sharedFeatureApp: "gemini" },
  grokbuild: { ...STANDARD_APP, sharedFeatureApp: "grokbuild" },
  opencode: { ...ADDITIVE_APP, omo: true, sharedFeatureApp: "opencode" },
  openclaw: {
    ...ADDITIVE_APP,
    skills: false,
    prompts: false,
    mcp: false,
    setAsDefault: "defaultModel",
    healthBanner: true,
    toolbar: "openclaw",
    sharedFeatureApp: "openclaw",
  },
  hermes: {
    ...ADDITIVE_APP,
    prompts: false,
    setAsDefault: "switch",
    toolbar: "hermes",
    sharedFeatureApp: "hermes",
  },
};

/**
 * Apps that can be taken over by the local proxy (and so have failover queues,
 * auto-failover config and pricing defaults). Every proxy/failover UI list is
 * derived from this; keep it in sync with `APP_CAPABILITIES[*].failover`.
 */
export const PROXY_APP_IDS = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
] as const satisfies readonly AppId[];

export type ProxyAppId = (typeof PROXY_APP_IDS)[number];

/** App IDs shown in Skills panels (excludes OpenClaw — it doesn't support Skills) */
export const SKILLS_APP_IDS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "hermes",
];

/** App IDs shown in MCP panels (excludes OpenClaw) */
export const MCP_APP_IDS: AppId[] = [...SKILLS_APP_IDS];

export const APP_ICON_MAP: Record<AppId, AppConfig> = {
  claude: {
    label: "Claude",
    icon: <ClaudeIcon size={14} />,
    activeClass:
      "bg-orange-500/10 ring-1 ring-orange-500/20 hover:bg-orange-500/20 text-orange-600 dark:text-orange-400",
    badgeClass:
      "bg-orange-500/10 text-orange-700 dark:text-orange-300 hover:bg-orange-500/20 border-0 gap-1.5",
  },
  "claude-desktop": {
    label: "Claude Desktop",
    icon: <ClaudeIcon size={14} />,
    activeClass:
      "bg-amber-500/10 ring-1 ring-amber-500/20 hover:bg-amber-500/20 text-amber-700 dark:text-amber-300",
    badgeClass:
      "bg-amber-500/10 text-amber-700 dark:text-amber-300 hover:bg-amber-500/20 border-0 gap-1.5",
  },
  codex: {
    label: "Codex",
    icon: <CodexIcon size={14} />,
    activeClass:
      "bg-green-500/10 ring-1 ring-green-500/20 hover:bg-green-500/20 text-green-600 dark:text-green-400",
    badgeClass:
      "bg-green-500/10 text-green-700 dark:text-green-300 hover:bg-green-500/20 border-0 gap-1.5",
  },
  gemini: {
    label: "Gemini",
    icon: <GeminiIcon size={14} />,
    activeClass:
      "bg-blue-500/10 ring-1 ring-blue-500/20 hover:bg-blue-500/20 text-blue-600 dark:text-blue-400",
    badgeClass:
      "bg-blue-500/10 text-blue-700 dark:text-blue-300 hover:bg-blue-500/20 border-0 gap-1.5",
  },
  grokbuild: {
    label: "Grok Build",
    icon: (
      <ProviderIcon
        icon="grok"
        name="Grok Build"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-cyan-500/10 ring-1 ring-cyan-500/20 hover:bg-cyan-500/20 text-cyan-700 dark:text-cyan-300",
    badgeClass:
      "bg-cyan-500/10 text-cyan-700 dark:text-cyan-300 hover:bg-cyan-500/20 border-0 gap-1.5",
  },
  opencode: {
    label: "OpenCode",
    icon: (
      <ProviderIcon
        icon="opencode"
        name="OpenCode"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-indigo-500/10 ring-1 ring-indigo-500/20 hover:bg-indigo-500/20 text-indigo-600 dark:text-indigo-400",
    badgeClass:
      "bg-indigo-500/10 text-indigo-700 dark:text-indigo-300 hover:bg-indigo-500/20 border-0 gap-1.5",
  },
  openclaw: {
    label: "OpenClaw",
    icon: <OpenClawIcon size={14} />,
    activeClass:
      "bg-rose-500/10 ring-1 ring-rose-500/20 hover:bg-rose-500/20 text-rose-600 dark:text-rose-400",
    badgeClass:
      "bg-rose-500/10 text-rose-700 dark:text-rose-300 hover:bg-rose-500/20 border-0 gap-1.5",
  },
  hermes: {
    label: "Hermes",
    icon: (
      <ProviderIcon
        icon="hermes"
        name="Hermes"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-violet-500/10 ring-1 ring-violet-500/20 hover:bg-violet-500/20 text-violet-600 dark:text-violet-400",
    badgeClass:
      "bg-violet-500/10 text-violet-700 dark:text-violet-300 hover:bg-violet-500/20 border-0 gap-1.5",
  },
};

/** Display name of an app (brand name, not translated). */
export const getAppLabel = (id: AppId): string => APP_ICON_MAP[id].label;
