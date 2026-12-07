/**
 * Preview helper for pasting several MCP servers at once.
 *
 * Mirrors `parse_mcp_servers_json` in `src-tauri/src/services/mcp.rs`, which
 * stays the source of truth (it also enforces the size/count limits). Accepted
 * shapes:
 * 1. `{ "mcpServers": { "<id>": {...} } }` (other top-level keys are ignored);
 * 2. a bare `{ "<id>": {...} }` map whose values all look like server specs
 *    (an object with `command`, `url` or `type`);
 * 3. one or more `"<id>": {...}` fragments without the surrounding braces.
 */
export type DetectMcpServerIdsResult =
  | { ids: string[] }
  | { error: "invalidJson" | "noServers" };

type JsonObject = Record<string, unknown>;

const isJsonObject = (value: unknown): value is JsonObject =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const looksLikeServerSpec = (value: unknown): boolean =>
  isJsonObject(value) &&
  ("command" in value || "url" in value || "type" in value);

export function detectMcpServerIds(text: string): DetectMcpServerIdsResult {
  let source = text.trim();
  if (!source) return { error: "noServers" };

  if (source.startsWith('"')) {
    const fragment = source.endsWith(",") ? source.slice(0, -1) : source;
    source = `{${fragment}}`;
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(source);
  } catch {
    return { error: "invalidJson" };
  }
  if (!isJsonObject(parsed)) return { error: "noServers" };

  let servers: unknown;
  if (Object.prototype.hasOwnProperty.call(parsed, "mcpServers")) {
    servers = parsed.mcpServers;
  } else if (Object.values(parsed).every(looksLikeServerSpec)) {
    servers = parsed;
  }
  if (!isJsonObject(servers)) return { error: "noServers" };

  const ids = Object.keys(servers);
  return ids.length > 0 ? { ids } : { error: "noServers" };
}
