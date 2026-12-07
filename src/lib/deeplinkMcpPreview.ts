/**
 * Read-only summary of an MCP server definition taken from a deep link, for
 * the import confirmation dialog. Env and header values may hold secrets, so
 * only their names are exposed.
 */
export interface McpServerPreview {
  kind: "stdio" | "remote" | "unknown";
  /** `command` followed by every arg, quoted where needed (display only). */
  commandLine?: string;
  cwd?: string;
  envKeys: string[];
  url?: string;
  headerKeys: string[];
}

const REMOTE_TYPES = new Set([
  "http",
  "sse",
  "streamable",
  "streamable-http",
  "streamable_http",
  "streamableHttp",
]);

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const stringify = (value: unknown): string =>
  typeof value === "string" ? value : JSON.stringify(value);

/** Quotes a token that would otherwise read as several tokens (or none). */
const quoteCommandToken = (token: string): string =>
  token !== "" && !/[\s"']/.test(token)
    ? token
    : `"${token.replace(/"/g, '\\"')}"`;

const objectKeys = (value: unknown): string[] =>
  isRecord(value) ? Object.keys(value) : [];

export function describeMcpServerSpec(spec: unknown): McpServerPreview {
  if (!isRecord(spec)) {
    return { kind: "unknown", envKeys: [], headerKeys: [] };
  }

  const type = typeof spec.type === "string" ? spec.type : undefined;
  const command = typeof spec.command === "string" ? spec.command : undefined;
  const url = typeof spec.url === "string" ? spec.url : undefined;

  const kind: McpServerPreview["kind"] =
    command !== undefined || type === "stdio"
      ? "stdio"
      : url !== undefined || (type !== undefined && REMOTE_TYPES.has(type))
        ? "remote"
        : "unknown";

  let commandLine: string | undefined;
  if (command !== undefined) {
    const args = Array.isArray(spec.args)
      ? spec.args
      : spec.args === undefined || spec.args === null
        ? []
        : [spec.args];
    commandLine = [command, ...args.map(stringify)]
      .map(quoteCommandToken)
      .join(" ");
  }

  const preview: McpServerPreview = {
    kind,
    envKeys: objectKeys(spec.env),
    headerKeys: [
      ...new Set([
        ...objectKeys(spec.headers),
        ...objectKeys(spec.http_headers),
      ]),
    ],
  };
  if (commandLine !== undefined) preview.commandLine = commandLine;
  if (typeof spec.cwd === "string" && spec.cwd !== "") preview.cwd = spec.cwd;
  if (url !== undefined) preview.url = url;
  return preview;
}
