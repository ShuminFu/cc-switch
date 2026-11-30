/**
 * Crash diagnostics for error boundaries (CCS-526).
 *
 * Keeps a small ring buffer of the most recent IPC calls (command name,
 * outcome, duration — never arguments or results) and builds a plain-text
 * report from it. Everything that goes into the report passes through
 * `redactSecrets`, so a copied report never contains API keys or tokens even
 * when an error message quotes one.
 */

export interface IpcCallRecord {
  command: string;
  ok: boolean;
  durationMs: number;
  at: string;
}

const MAX_IPC_RECORDS = 20;
const ipcCalls: IpcCallRecord[] = [];

/** Record one finished IPC call. Only the command name is stored. */
export function recordIpcCall(
  command: string,
  ok: boolean,
  durationMs: number,
) {
  ipcCalls.push({
    command,
    ok,
    durationMs: Math.round(durationMs),
    at: new Date().toISOString(),
  });
  if (ipcCalls.length > MAX_IPC_RECORDS) {
    ipcCalls.splice(0, ipcCalls.length - MAX_IPC_RECORDS);
  }
}

export function getRecentIpcCalls(): readonly IpcCallRecord[] {
  return ipcCalls;
}

/** Test helper. */
export function clearIpcCalls() {
  ipcCalls.length = 0;
}

const SECRET_PATTERNS: Array<[RegExp, string]> = [
  // Provider keys: sk-…, sk-ant-…, ghp_…, gho_…, xoxb-…, AKIA…, AIza…
  [/\b(sk|rk|pk)-[A-Za-z0-9_-]{8,}/g, "$1-[REDACTED]"],
  [/\bgh[pousr]_[A-Za-z0-9]{16,}/g, "[REDACTED]"],
  [/\bxox[abprs]-[A-Za-z0-9-]{10,}/g, "[REDACTED]"],
  [/\bAKIA[0-9A-Z]{16}\b/g, "[REDACTED]"],
  [/\bAIza[0-9A-Za-z_-]{20,}/g, "[REDACTED]"],
  // JWTs
  [
    /\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}/g,
    "[REDACTED]",
  ],
  // Authorization headers
  [/\b(Bearer|Basic|Token)\s+[A-Za-z0-9._~+/=-]{8,}/gi, "$1 [REDACTED]"],
  // key=value / "key": "value" for secret-looking names
  [
    /((?:api[_-]?key|apikey|token|secret|password|passwd|authorization|access[_-]?key|auth)["']?\s*[:=]\s*["']?)[^\s"',;&}]{4,}/gi,
    "$1[REDACTED]",
  ],
  // user:password@ in URLs
  [/(\/\/[^/\s:@]+:)[^/\s@]+@/g, "$1[REDACTED]@"],
];

export function redactSecrets(text: string): string {
  let out = text;
  for (const [pattern, replacement] of SECRET_PATTERNS) {
    out = out.replace(pattern, replacement);
  }
  return out;
}

export interface DiagnosticsInput {
  error: unknown;
  scope: string;
  appVersion?: string;
  componentStack?: string;
}

function describeError(error: unknown): string {
  if (error instanceof Error) {
    return `${error.name}: ${error.message}\n${error.stack ?? ""}`.trim();
  }
  try {
    return typeof error === "string" ? error : JSON.stringify(error);
  } catch {
    return String(error);
  }
}

export function buildDiagnostics({
  error,
  scope,
  appVersion,
  componentStack,
}: DiagnosticsInput): string {
  const nav = typeof navigator !== "undefined" ? navigator : undefined;
  const lines = [
    "CC Switch diagnostics",
    `Time: ${new Date().toISOString()}`,
    `Version: ${appVersion ?? "unknown"}`,
    `OS: ${nav?.platform ?? "unknown"} | ${nav?.userAgent ?? "unknown"}`,
    `Scope: ${scope}`,
    "",
    "Error:",
    describeError(error),
  ];
  if (componentStack) {
    lines.push("", "Component stack:", componentStack.trim());
  }
  lines.push("", `Last IPC calls (${ipcCalls.length}):`);
  for (const call of ipcCalls) {
    lines.push(
      `  ${call.at} ${call.command} ${call.ok ? "ok" : "error"} ${call.durationMs}ms`,
    );
  }
  return redactSecrets(lines.join("\n"));
}
