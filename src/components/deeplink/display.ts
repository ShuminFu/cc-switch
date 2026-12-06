/**
 * Pure display helpers for the deep-link confirmation dialog.
 *
 * A `ccswitch://` link can be triggered by any web page, so the dialog must
 * show everything that will be written (full command line, cwd, URL, env and
 * header names) while keeping secret values off the screen.
 */

export interface McpServerDisplay {
  /** `type` of the spec; a spec without `type` is stdio (same as the backend). */
  transport: string;
  command?: string;
  /** Every argument, untruncated, in order. */
  args: string[];
  cwd?: string;
  url?: string;
  /** Names of the environment variables (values are never exposed here). */
  envKeys: string[];
  /** Names of the HTTP headers (values are never exposed here). */
  headerKeys: string[];
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const asString = (value: unknown): string | undefined =>
  typeof value === "string" ? value : undefined;

const stringifyArg = (value: unknown): string =>
  typeof value === "string" ? value : JSON.stringify(value);

/**
 * Describe an MCP server spec (standard `mcpServers` entry) for display.
 * Unknown or malformed fields are tolerated: the backend rejects invalid
 * specs, this only has to show what the link contains.
 */
export function describeMcpServer(spec: unknown): McpServerDisplay {
  if (!isRecord(spec)) {
    return { transport: "stdio", args: [], envKeys: [], headerKeys: [] };
  }

  const transport = asString(spec.type) ?? "stdio";
  const args = Array.isArray(spec.args) ? spec.args.map(stringifyArg) : [];
  const envKeys = isRecord(spec.env) ? Object.keys(spec.env) : [];
  const headerKeys = isRecord(spec.headers) ? Object.keys(spec.headers) : [];

  return {
    transport,
    command: asString(spec.command),
    args,
    cwd: asString(spec.cwd),
    url: asString(spec.url),
    envKeys,
    headerKeys,
  };
}
