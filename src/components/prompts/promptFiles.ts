import type { AppId } from "@/lib/api";

/**
 * Live prompt file each app reads (mirrors the backend `prompt_file_path`).
 */
const PROMPT_FILE_NAMES: Record<AppId, string> = {
  claude: "CLAUDE.md",
  "claude-desktop": "CLAUDE.md",
  codex: "AGENTS.md",
  gemini: "GEMINI.md",
  grokbuild: "AGENTS.md",
  opencode: "AGENTS.md",
  openclaw: "AGENTS.md",
  hermes: "AGENTS.md",
};

export function promptFileName(appId: AppId): string {
  return PROMPT_FILE_NAMES[appId];
}
