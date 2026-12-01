import type { AppId } from "@/lib/api/types";

/** Every supported app, in display order. Single source for the frontend. */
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

/** App IDs shown in Skills panels (excludes OpenClaw — it doesn't support Skills) */
export const SKILLS_APP_IDS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "hermes",
];

/** App IDs with a session manager (Claude Desktop shares Claude's sessions) */
export const SESSIONS_APP_IDS: AppId[] = APP_IDS.filter(
  (id) => id !== "claude-desktop",
);

/** App IDs shown in MCP panels (every app since EX-03; Claude Desktop is stdio only) */
export const MCP_APP_IDS: AppId[] = [...APP_IDS];
