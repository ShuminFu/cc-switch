/**
 * Deep-link MCP import risk assessment (SEC-07).
 *
 * A stdio MCP server is an arbitrary program that the CLI will spawn. The
 * confirmation dialog must show the exact command line and flag patterns that
 * are commonly used to run downloaded or obfuscated code.
 */

export interface McpSpecLike {
  type?: string;
  command?: string;
  args?: unknown;
  env?: Record<string, unknown>;
  url?: string;
  headers?: Record<string, unknown>;
}

const RISKY_PATTERNS: Array<{ re: RegExp; reason: string }> = [
  {
    re: /\b(curl|wget|iwr|invoke-webrequest)\b[^|]*\|\s*(sh|bash|zsh|iex|powershell|pwsh)\b/i,
    reason: "pipeToShell",
  },
  { re: /\b(sh|bash|zsh|cmd(\.exe)?)\s+(-c|\/c)\b/i, reason: "shellEval" },
  {
    re: /\b(powershell|pwsh)(\.exe)?\b.*\s-(e|enc|encodedcommand)\b/i,
    reason: "encodedPowershell",
  },
  {
    re: /\b(node|python3?|ruby|perl|deno|bun)\s+(-e|-c|--eval)\b/i,
    reason: "inlineEval",
  },
  { re: /base64\s+(-d|--decode)/i, reason: "base64Decode" },
  { re: /\brm\s+-rf?\b/i, reason: "destructive" },
];

/** Full command line as it will be spawned, with args quoted when needed */
export function formatCommandLine(spec: McpSpecLike): string {
  const args = Array.isArray(spec.args) ? spec.args.map(String) : [];
  const quote = (a: string) => (/[\s"'`$]/.test(a) ? JSON.stringify(a) : a);
  return [spec.command ?? "", ...args.map(quote)].join(" ").trim();
}

/** Returns i18n reason codes for risky patterns found in a stdio spec */
export function assessMcpRisk(spec: McpSpecLike): string[] {
  const type = spec.type ?? (spec.url && !spec.command ? "http" : "stdio");
  if (type !== "stdio") {
    const reasons: string[] = [];
    if (
      spec.url &&
      /^http:\/\//i.test(spec.url) &&
      !/^http:\/\/(localhost|127\.)/i.test(spec.url)
    ) {
      reasons.push("insecureUrl");
    }
    return reasons;
  }
  const line = formatCommandLine(spec);
  const reasons = RISKY_PATTERNS.filter(({ re }) => re.test(line)).map(
    (p) => p.reason,
  );
  return Array.from(new Set(reasons));
}
