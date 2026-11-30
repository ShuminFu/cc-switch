/** Status bar and quick pick texts (no vscode dependency, unit tested). */
import type { ProviderList } from "./backend";

const APP_LABELS: Record<string, string> = {
  claude: "Claude",
  "claude-desktop": "Claude Desktop",
  codex: "Codex",
  gemini: "Gemini",
  grokbuild: "Grok Build",
  opencode: "OpenCode",
  openclaw: "OpenClaw",
  hermes: "Hermes",
};

export function appLabel(app: string): string {
  return APP_LABELS[app] ?? app;
}

export function currentName(list: ProviderList): string | undefined {
  return (
    list.providers.find((p) => p.current)?.name ??
    list.providers.find((p) => p.id === list.current)?.name
  );
}

/** `Claude: DeepSeek · Codex: OpenAI` (apps without a current provider are left out). */
export function statusText(lists: ProviderList[], maxLength = 60): string {
  const parts = lists
    .map((l) => {
      const name = currentName(l);
      return name ? `${appLabel(l.app)}: ${name}` : null;
    })
    .filter((p): p is string => p !== null);
  if (parts.length === 0) return "CC Switch";
  const text = parts.join(" · ");
  return text.length > maxLength ? `${text.slice(0, maxLength - 1)}…` : text;
}

export function tooltipText(lists: ProviderList[], via: "api" | "cli"): string {
  const lines = lists.map(
    (l) => `${appLabel(l.app)}: ${currentName(l) ?? "–"} (${l.providers.length})`,
  );
  lines.push("", via === "api" ? "Connected to CC Switch" : "Using cc-switch-cli");
  lines.push("Click to switch provider");
  return lines.join("\n");
}

export interface PickItem {
  label: string;
  description?: string;
  /** Provider id (or app id for the app picker). */
  value: string;
  picked?: boolean;
}

export function providerItems(list: ProviderList): PickItem[] {
  return list.providers.map((p) => ({
    label: p.current ? `$(check) ${p.name}` : p.name,
    description: p.category ?? undefined,
    value: p.id,
    picked: p.current,
  }));
}
