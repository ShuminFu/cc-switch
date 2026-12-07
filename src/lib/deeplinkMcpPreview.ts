import { tryDecodeBase64Utf8 } from "@/lib/utils/base64";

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
  /**
   * Every field not shown above. Target apps receive these verbatim and some
   * change behaviour (e.g. Claude Code runs `headersHelper`, Gemini's `trust`
   * skips tool confirmations), so none may stay hidden. `value` is left out
   * for secret-looking names; object values list only their keys.
   */
  otherFields: Array<{ key: string; value?: string }>;
}

const REMOTE_TYPES = new Set([
  "http",
  "sse",
  "streamable",
  "streamable-http",
  "streamable_http",
  "streamableHttp",
]);

const SECRET_FIELD_NAME = /token|secret|passw|key|auth|credential|cookie/i;

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const stringify = (value: unknown): string =>
  typeof value === "string" ? value : (JSON.stringify(value) ?? String(value));

/**
 * Replaces control, line-separator and invisible format characters (bidi
 * overrides, zero-width spaces, ...) with visible escapes, so a definition
 * cannot render differently from what is stored.
 */
export const revealInvisible = (text: string): string =>
  text.replace(/[\p{Cc}\p{Cf}\u2028\u2029]/gu, (char) => {
    if (char === "\n") return "\\n";
    if (char === "\r") return "\\r";
    if (char === "\t") return "\\t";
    const code = char.codePointAt(0) ?? 0;
    return `\\u{${code.toString(16).toUpperCase()}}`;
  });

/** Quotes a token that would otherwise read as several tokens (or none). */
const quoteCommandToken = (token: string): string =>
  token !== "" && !/[\s"']/.test(token)
    ? token
    : `"${token.replace(/"/g, '\\"')}"`;

const objectKeys = (value: unknown): string[] =>
  isRecord(value) ? Object.keys(value).map(revealInvisible) : [];

const describeOtherValue = (
  key: string,
  value: unknown,
): string | undefined => {
  if (SECRET_FIELD_NAME.test(key)) return undefined;
  if (isRecord(value)) return `{ ${objectKeys(value).join(", ")} }`;
  return revealInvisible(stringify(value));
};

export function describeMcpServerSpec(spec: unknown): McpServerPreview {
  if (!isRecord(spec)) {
    return { kind: "unknown", envKeys: [], headerKeys: [], otherFields: [] };
  }

  const type = typeof spec.type === "string" ? spec.type : undefined;
  const command = typeof spec.command === "string" ? spec.command : undefined;
  const url = typeof spec.url === "string" ? spec.url : undefined;
  const cwd = typeof spec.cwd === "string" ? spec.cwd : undefined;

  const kind: McpServerPreview["kind"] =
    command !== undefined || type === "stdio"
      ? "stdio"
      : url !== undefined || (type !== undefined && REMOTE_TYPES.has(type))
        ? "remote"
        : "unknown";

  // Fields rendered by the dedicated rows; anything else goes to otherFields.
  const shown = new Set<string>();
  if (type === "stdio" || (type !== undefined && REMOTE_TYPES.has(type))) {
    shown.add("type");
  }
  if (url !== undefined) shown.add("url");
  if (cwd !== undefined) shown.add("cwd");
  if (isRecord(spec.env)) shown.add("env");
  if (isRecord(spec.headers)) shown.add("headers");
  if (isRecord(spec.http_headers)) shown.add("http_headers");

  let commandLine: string | undefined;
  if (command !== undefined) {
    shown.add("command");
    shown.add("args");
    const args = Array.isArray(spec.args)
      ? spec.args
      : spec.args === undefined || spec.args === null
        ? []
        : [spec.args];
    commandLine = revealInvisible(
      [command, ...args.map(stringify)].map(quoteCommandToken).join(" "),
    );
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
    otherFields: Object.entries(spec)
      .filter(([key]) => !shown.has(key))
      .map(([key, value]) => {
        const field: { key: string; value?: string } = {
          key: revealInvisible(key),
        };
        const described = describeOtherValue(key, value);
        if (described !== undefined) field.value = described;
        return field;
      }),
  };
  if (commandLine !== undefined) preview.commandLine = commandLine;
  if (cwd !== undefined && cwd !== "") preview.cwd = revealInvisible(cwd);
  if (url !== undefined) preview.url = revealInvisible(url);
  return preview;
}

export type McpDeeplinkPreview =
  | { ok: true; servers: Array<{ id: string; preview: McpServerPreview }> }
  | { ok: false };

/**
 * Decodes and parses the `config` of an MCP deep link the way the backend
 * import does. Anything the backend would reject, or that cannot be shown in
 * full (no servers), is not ok, so the dialog can refuse to import it.
 */
export function parseMcpDeeplinkPreview(config?: string): McpDeeplinkPreview {
  if (!config) return { ok: false };
  const decoded = tryDecodeBase64Utf8(config);
  if (decoded === null) return { ok: false };

  let parsed: unknown;
  try {
    parsed = JSON.parse(decoded);
  } catch {
    return { ok: false };
  }

  const mcpServers = isRecord(parsed) ? parsed.mcpServers : undefined;
  if (!isRecord(mcpServers)) return { ok: false };
  const entries = Object.entries(mcpServers);
  if (entries.length === 0) return { ok: false };

  return {
    ok: true,
    servers: entries.map(([id, spec]) => ({
      id,
      preview: describeMcpServerSpec(spec),
    })),
  };
}
