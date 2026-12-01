/** Status bar and quick pick texts (no vscode dependency, unit tested). */
import type { BudgetStatus, McpServerEntry, ProviderList, UsageToday } from "./backend";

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

/** Today's spend and the budget closest to (or over) its limit. */
export interface Spend {
  usage?: UsageToday;
  budgets?: BudgetStatus[];
}

/** The enabled budget with the highest percentage. */
export function topBudget(budgets: BudgetStatus[] = []): BudgetStatus | undefined {
  return budgets
    .filter((b) => b.budget.enabled !== false)
    .reduce<BudgetStatus | undefined>(
      (top, b) => (!top || b.percent > top.percent ? b : top),
      undefined,
    );
}

export function money(value: string | number | undefined): string {
  const n = typeof value === "string" ? Number.parseFloat(value) : (value ?? 0);
  return `$${(Number.isFinite(n) ? n : 0).toFixed(2)}`;
}

/** Status bar part: `$2.75 today · Daily 80%` (with an icon from 80%). */
export function spendText(spend: Spend): string | undefined {
  if (!spend.usage) return undefined;
  const parts = [`${money(spend.usage.totalCost)} today`];
  const top = topBudget(spend.budgets);
  if (top) {
    const icon = top.exceeded ? "$(error) " : top.percent >= 80 ? "$(warning) " : "";
    parts.push(`${icon}${top.budget.name} ${Math.round(top.percent)}%`);
  }
  return parts.join(" · ");
}

export function spendTooltip(spend: Spend): string[] {
  if (!spend.usage) return [];
  const lines = [
    `Today: ${money(spend.usage.totalCost)} (${spend.usage.totalRequests} requests)`,
  ];
  for (const b of spend.budgets ?? []) {
    if (b.budget.enabled === false) continue;
    lines.push(
      `${b.budget.name}: ${money(b.spentUsd)} / ${money(b.budget.amountUsd)} (${Math.round(b.percent)}%)${b.exceeded ? " exceeded" : ""}`,
    );
  }
  return lines;
}

/** Full status bar text: providers, then spend. */
export function statusLine(lists: ProviderList[], spend: Spend, maxLength = 90): string {
  const providers = statusText(lists, 60);
  const spent = spendText(spend);
  const text = spent ? `${providers} · ${spent}` : providers;
  return text.length > maxLength ? `${text.slice(0, maxLength - 1)}…` : text;
}

/** A row of the MCP tree: a server, or one app under it (toggle). */
export interface McpNode {
  server: McpServerEntry;
  /** `undefined` for the server row itself. */
  app?: string;
  enabled?: boolean;
}

export function mcpChildren(server: McpServerEntry, apps: string[]): McpNode[] {
  return apps
    .filter((a) => a in server.apps)
    .map((app) => ({ server, app, enabled: server.apps[app] === true }));
}

export function mcpServerDescription(server: McpServerEntry): string {
  const on = Object.entries(server.apps)
    .filter(([, enabled]) => enabled)
    .map(([app]) => appLabel(app));
  return `${server.transport} · ${on.length ? on.join(", ") : "off"}`;
}
