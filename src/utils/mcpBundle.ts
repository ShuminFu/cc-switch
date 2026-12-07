import {
  checkMcpSpecShape,
  type McpSpecIssue,
} from "@/components/mcp/mcpSpecRules";

/**
 * Why one entry of a pasted bundle cannot be imported as a new server.
 * - `invalidId`: same rules as the backend's `validate_deeplink_mcp_id`;
 * - `notObject`: the server definition is not a JSON object;
 * - the rest come from `checkMcpSpecShape`.
 */
export type McpBundleIssue = McpSpecIssue | "invalidId" | "notObject";

export interface McpBundleEntry {
  id: string;
  spec: unknown;
  issue?: McpBundleIssue;
  /** The spec contains VS Code `${input:…}` placeholders that stay literal. */
  hasInputPlaceholder: boolean;
}

export type McpBundleError = "invalidJson" | "notObject" | "noServers";

export interface McpBundleParseResult {
  servers: McpBundleEntry[];
  error?: McpBundleError;
}

/** Mirrors `MAX_DEEPLINK_MCP_ID_CHARS` in src-tauri/src/deeplink/mcp.rs. */
export const MAX_MCP_ID_CHARS = 128;

/** Mirrors `MAX_BULK_IMPORT_SERVERS` in src-tauri/src/commands/mcp.rs. */
export const MAX_MCP_BULK_IMPORT = 100;

const CONTROL_CHAR_RE = /\p{Cc}/u;
const INPUT_PLACEHOLDER = "${input:";

const isPlainObject = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

/**
 * Same rules as the backend's `validate_deeplink_mcp_id`: non-empty, no
 * leading/trailing whitespace, at most 128 characters, no control characters.
 * Ids are never trimmed here: the backend rejects surrounding whitespace on
 * purpose.
 */
export function isValidMcpServerId(id: string): boolean {
  if (id.length === 0) return false;
  if (id.trim() !== id) return false;
  if ([...id].length > MAX_MCP_ID_CHARS) return false;
  return !CONTROL_CHAR_RE.test(id);
}

const containsInputPlaceholder = (value: unknown): boolean => {
  if (typeof value === "string") return value.includes(INPUT_PLACEHOLDER);
  if (Array.isArray(value)) return value.some(containsInputPlaceholder);
  if (isPlainObject(value)) {
    return Object.values(value).some(containsInputPlaceholder);
  }
  return false;
};

const looksLikeServerSpec = (value: unknown): boolean =>
  isPlainObject(value) &&
  ("command" in value || "url" in value || "type" in value);

const toEntry = (id: string, spec: unknown): McpBundleEntry => {
  let issue: McpBundleIssue | undefined;
  if (!isValidMcpServerId(id)) {
    issue = "invalidId";
  } else if (!isPlainObject(spec)) {
    issue = "notObject";
  } else {
    issue = checkMcpSpecShape(spec) ?? undefined;
  }
  return {
    id,
    spec,
    ...(issue ? { issue } : {}),
    hasInputPlaceholder: containsInputPlaceholder(spec),
  };
};

/**
 * Parse pasted text holding several MCP servers. Accepted shapes:
 * - `{"mcpServers": {...}}` (Claude / Cursor / most READMEs; other keys ignored);
 * - `{"servers": {...}}` (VS Code; top-level `inputs` ignored);
 * - a bare map of id → spec, where every value has `command`, `url` or `type`;
 * - a single `"id": {...}` fragment.
 */
export function parseMcpServersBundle(text: string): McpBundleParseResult {
  let trimmed = text.trim();
  if (!trimmed) {
    return { servers: [], error: "noServers" };
  }

  // `"id": {...}` fragment → wrap it into an object
  const isFragment = trimmed.startsWith('"');
  if (isFragment) {
    trimmed = `{${trimmed}}`;
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return { servers: [], error: "invalidJson" };
  }

  if (!isPlainObject(parsed)) {
    return { servers: [], error: "notObject" };
  }

  let map: Record<string, unknown> | undefined;
  if (isPlainObject(parsed.mcpServers)) {
    map = parsed.mcpServers;
  } else if (isPlainObject(parsed.servers)) {
    map = parsed.servers;
  } else {
    const values = Object.values(parsed);
    if (
      isFragment ||
      (values.length > 0 && values.every(looksLikeServerSpec))
    ) {
      map = parsed;
    }
  }

  if (!map || Object.keys(map).length === 0) {
    return { servers: [], error: "noServers" };
  }

  return {
    servers: Object.entries(map).map(([id, spec]) => toEntry(id, spec)),
  };
}
