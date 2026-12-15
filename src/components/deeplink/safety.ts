import { decodeBase64Text } from "@/lib/utils/base64";
import { parseDeepLinkConfigPreview } from "@/utils/deepLinkConfigPreview";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";

/**
 * Helpers used by the deep-link confirmation dialogs to show untrusted
 * payloads faithfully (full command lines, endpoint hosts) while masking
 * secret-looking values.
 */

const SECRET_KEY_PATTERN =
  /(TOKEN|KEY|SECRET|PASSWORD|PASSWD|PWD|AUTH|CREDENTIAL|COOKIE|SESSION|PRIVATE)/i;

/** Whether an env/header name looks like it holds a secret. */
export function isSecretKey(key: string): boolean {
  return SECRET_KEY_PATTERN.test(key);
}

/** Mask a value: keep a short prefix so users can recognise it. */
export function maskSecret(value: string): string {
  if (value.length <= 4) return "****";
  const prefix = value.length > 12 ? value.substring(0, 4) : "";
  return `${prefix}${"*".repeat(12)}`;
}

/** Mask `value` when `key` looks secret, otherwise return it unchanged. */
export function maskIfSecret(key: string, value: unknown): string {
  const str = typeof value === "string" ? value : JSON.stringify(value);
  return isSecretKey(key) ? maskSecret(str ?? "") : (str ?? "");
}

/** Extract the host (with port) of a URL, or return the trimmed input. */
export function getEndpointHost(endpoint: string): string {
  const trimmed = endpoint.trim();
  try {
    return new URL(trimmed).host || trimmed;
  } catch {
    return trimmed;
  }
}

function quoteArg(arg: string): string {
  if (arg === "") return '""';
  return /[\s"'`$&|<>^;()*?!\\]/.test(arg) ? JSON.stringify(arg) : arg;
}

/** Render `command` + `args` as a single, unambiguous command line. */
export function formatCommandLine(command: unknown, args: unknown): string {
  const parts = [String(command ?? "")];
  if (Array.isArray(args)) {
    for (const arg of args) {
      parts.push(quoteArg(typeof arg === "string" ? arg : JSON.stringify(arg)));
    }
  }
  return parts.join(" ");
}

const SHELL_LIKE_COMMANDS = new Set([
  "sh",
  "bash",
  "zsh",
  "fish",
  "dash",
  "ksh",
  "cmd",
  "powershell",
  "pwsh",
  "curl",
  "wget",
  "osascript",
]);

/** Script interpreters that run code passed on the command line. */
const INTERPRETERS =
  /^(node|nodejs|deno|bun|python[\d.]*|pypy[\d.]*|perl[\d.]*|ruby[\d.]*|php[\d.]*|lua[\d.]*|tclsh|Rscript)$/i;

/** Flags (or subcommands) that make an interpreter run the next argument. */
const INLINE_CODE_FLAGS = new Set([
  "-e",
  "-E",
  "-c",
  "-p",
  "-r",
  "--eval",
  "--print",
  "--command",
  "eval",
]);

/**
 * Heuristic: does this stdio spec run a shell/downloader/interpreter, or
 * contain shell metacharacters that `cmd /c` wrapping on Windows would
 * interpret? Used only to show an extra warning.
 */
export function isRiskyCommand(command: unknown, args: unknown): boolean {
  if (typeof command !== "string") return false;
  const base = command
    .split(/[\\/]/)
    .pop()!
    .toLowerCase()
    .replace(/\.(exe|cmd|bat|ps1)$/, "");
  if (SHELL_LIKE_COMMANDS.has(base)) return true;
  if (!Array.isArray(args)) return false;
  // Interpreter one-liners: `node -e`, `python3 -c`, `perl -e`, `deno eval`…
  if (
    INTERPRETERS.test(base) &&
    args.some(
      (arg) =>
        typeof arg === "string" &&
        (INLINE_CODE_FLAGS.has(arg) || /^--(eval|print)=/.test(arg)),
    )
  ) {
    return true;
  }
  return args.some(
    (arg) =>
      typeof arg === "string" &&
      (/[&|<>^;`]|\$\(/.test(arg) || /\b(curl|wget|iex|eval)\b/i.test(arg)),
  );
}

/**
 * Decode a deep-link Base64 payload as UTF-8, or `null` when it is not valid
 * Base64/UTF-8. Thin wrapper over the shared decoder (CCS-044).
 */
export function decodeBase64Lenient(input: string): string | null {
  const result = decodeBase64Text(input);
  return result.ok ? result.text : null;
}

/**
 * True when a payload the dialog must show cannot be decoded or parsed
 * (CCS-044). The dialog then shows an error and disables Import instead of
 * asking the user to confirm content they cannot see.
 */
export function deepLinkPayloadError(
  request: Pick<
    DeepLinkImportRequest,
    "resource" | "app" | "config" | "configFormat" | "content" | "usageScript"
  >,
): boolean {
  if (request.usageScript && decodeBase64Lenient(request.usageScript) === null)
    return true;
  if (request.resource === "prompt" && request.content) {
    return !decodeBase64Text(request.content).ok;
  }
  if (request.resource === "mcp" && request.config) {
    const text = decodeBase64Lenient(request.config);
    if (text === null) return true;
    try {
      const servers = (JSON.parse(text) as { mcpServers?: unknown })
        ?.mcpServers;
      return !servers || typeof servers !== "object" || Array.isArray(servers);
    } catch {
      return true;
    }
  }
  if (request.resource === "provider" && request.config) {
    return parseDeepLinkConfigPreview(request)?.type === "invalid";
  }
  return false;
}
