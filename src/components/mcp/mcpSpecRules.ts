/**
 * Pure structure checks for one MCP server spec, mirroring the backend's
 * `validate_server_spec` (src-tauri/src/mcp/validation.rs):
 * - `type` is "stdio", "http" or "sse", or omitted / not a string (treated
 *   as stdio, like the backend's `as_str()` lookup);
 * - stdio needs a non-blank string `command`;
 * - http / sse need a non-blank string `url`.
 *
 * Returns the issue key (translated by callers) or null when the shape is OK.
 */
export type McpSpecIssue = "commandRequired" | "urlRequired" | "invalidType";

const isNonBlankString = (value: unknown): boolean =>
  typeof value === "string" && value.trim() !== "";

export function checkMcpSpecShape(
  spec: Record<string, unknown>,
): McpSpecIssue | null {
  const type = typeof spec.type === "string" ? spec.type : undefined;
  if (type === undefined || type === "stdio") {
    return isNonBlankString(spec.command) ? null : "commandRequired";
  }
  if (type === "http" || type === "sse") {
    return isNonBlankString(spec.url) ? null : "urlRequired";
  }
  return "invalidType";
}
