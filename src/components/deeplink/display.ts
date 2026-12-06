/**
 * Pure display helpers for the deep-link confirmation dialog.
 *
 * A `ccswitch://` link can be triggered by any web page, so the dialog must
 * show everything that will be written (full command line, cwd, URL, env and
 * header names) while keeping secret values off the screen.
 *
 * Masking is screen privacy for the user's own keys, not a security boundary.
 */

export const SECRET_MASK = "••••";

const SENSITIVE_KEY_PARTS = [
  "TOKEN",
  "KEY",
  "SECRET",
  "PASSWORD",
  "PASSWD",
  "PASS",
  "AUTH",
  "CREDENTIAL",
];

/** Whether a config/env/header key name likely holds a secret (case-insensitive). */
export function isSensitiveKey(key: string): boolean {
  const upper = key.toUpperCase();
  return SENSITIVE_KEY_PARTS.some((part) => upper.includes(part));
}

/**
 * Mask a secret value: short values are hidden entirely, longer ones keep only
 * a 4-character prefix so the user can recognise which key it is.
 */
export function maskSecret(value: string): string {
  if (value.length < 12) return SECRET_MASK;
  return `${value.slice(0, 4)}${SECRET_MASK}`;
}

/** Display value of a key/value pair: masked when the key is sensitive. */
export function displayValue(key: string, value: unknown): string {
  const text = typeof value === "string" ? value : JSON.stringify(value);
  return isSensitiveKey(key) ? maskSecret(text ?? "") : (text ?? "");
}

export interface DisplayEntry {
  key: string;
  /** Display-safe value (sensitive values already masked). */
  value: string;
}

export interface McpServerDisplay {
  /** `type` of the spec; a spec without `type` is stdio (same as the backend). */
  transport: string;
  command?: string;
  /** Every argument, untruncated, in order. */
  args: string[];
  cwd?: string;
  url?: string;
  /** Names of the environment variables. */
  envKeys: string[];
  /** Names of the HTTP headers. */
  headerKeys: string[];
  /** Environment variables with display-safe values (see `displayValue`). */
  env: DisplayEntry[];
  /** HTTP headers with display-safe values (see `displayValue`). */
  headers: DisplayEntry[];
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const asString = (value: unknown): string | undefined =>
  typeof value === "string" ? value : undefined;

const stringifyArg = (value: unknown): string =>
  typeof value === "string" ? value : JSON.stringify(value);

const toEntries = (record: Record<string, unknown>): DisplayEntry[] =>
  Object.entries(record).map(([key, value]) => ({
    key,
    value: displayValue(key, value),
  }));

/**
 * Describe an MCP server spec (standard `mcpServers` entry) for display.
 * Unknown or malformed fields are tolerated: the backend rejects invalid
 * specs, this only has to show what the link contains.
 */
export function describeMcpServer(spec: unknown): McpServerDisplay {
  if (!isRecord(spec)) {
    return {
      transport: "stdio",
      args: [],
      envKeys: [],
      headerKeys: [],
      env: [],
      headers: [],
    };
  }

  const transport = asString(spec.type) ?? "stdio";
  const args = Array.isArray(spec.args) ? spec.args.map(stringifyArg) : [];
  const env = isRecord(spec.env) ? toEntries(spec.env) : [];
  const headers = isRecord(spec.headers) ? toEntries(spec.headers) : [];

  return {
    transport,
    command: asString(spec.command),
    args,
    cwd: asString(spec.cwd),
    url: asString(spec.url),
    envKeys: env.map((entry) => entry.key),
    headerKeys: headers.map((entry) => entry.key),
    env,
    headers,
  };
}
