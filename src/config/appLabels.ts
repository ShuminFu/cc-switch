import type { AppId } from "@/lib/api/types";
import { getAppCapabilities } from "./appCapabilities";

/**
 * REF-27: app display names and app lists, in one place (no React, so query
 * hooks can import it). `appConfig.tsx` builds its icon map on top of it.
 */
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

/** Short brand names (toasts, tooltips, badges). */
export const APP_LABELS: Record<AppId, string> = {
  claude: "Claude",
  "claude-desktop": "Claude Desktop",
  codex: "Codex",
  gemini: "Gemini",
  grokbuild: "Grok Build",
  opencode: "OpenCode",
  openclaw: "OpenClaw",
  hermes: "Hermes",
};

/** Product names where the CLI is meant (app switcher, tool versions). */
export const APP_PRODUCT_NAMES: Record<AppId, string> = {
  ...APP_LABELS,
  claude: "Claude Code",
};

/** Label for an app id coming from the backend (falls back to the id). */
export function appLabel(appId: string): string {
  return (APP_LABELS as Record<string, string>)[appId] ?? appId;
}

/** Apps the local proxy can take over, in display order. */
export const PROXY_TAKEOVER_APP_IDS: readonly AppId[] = APP_ORDER.filter(
  (id) => getAppCapabilities(id).proxyTakeover,
);

/**
 * Apps whose sessions the session manager browses, in display order. Mirrors
 * the backend registry's session hooks (`session_hooks_come_from_the_registry`
 * in session_manager/mod.rs): every app except Claude Desktop.
 */
export const SESSION_APP_IDS: readonly AppId[] = APP_ORDER.filter(
  (id) => id !== "claude-desktop",
);

/** Product name for an app id from the backend (falls back to the id). */
export function appProductName(appId: string): string {
  return (APP_PRODUCT_NAMES as Record<string, string>)[appId] ?? appId;
}
