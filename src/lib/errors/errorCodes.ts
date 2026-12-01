// DX-09: stable backend error codes (REF-03, docs/dev/error-codes.md) shown
// in the UI with a "learn more" link into the user manual.

/** Codes documented in docs/dev/error-codes.md (one manual anchor each). */
export const DOCUMENTED_ERROR_CODES = [
  "CONFIG",
  "INVALID_INPUT",
  "IO",
  "JSON_PARSE",
  "TOML_PARSE",
  "JSON_SERIALIZE",
  "LOCK",
  "MCP_ID_REQUIRED",
  "MCP_SPEC_INVALID",
  "MCP_COMMAND_REQUIRED",
  "MCP_URL_REQUIRED",
  "MCP_CONFIG_PARSE",
  "MESSAGE",
  "HTTP_STATUS",
  "DATABASE",
  "OMO_CONFIG_NOT_FOUND",
  "ALL_PROVIDERS_CIRCUIT_OPEN",
  "NO_PROVIDERS_CONFIGURED",
  "PROVIDER_LIMIT_EXCEEDED",
  "OPERATION_FAILED",
  "NOT_FOUND",
] as const;

/** Anchor for localized (`AppError::Localized`, i18n-key) codes. */
export const LOCALIZED_ERROR_ANCHOR = "err-localized";

const MANUAL_REPO_URL =
  "https://github.com/farion1231/cc-switch/blob/main/docs/user-manual";
const MANUAL_LANGS = ["en", "zh", "ja", "de"] as const;
type ManualLang = (typeof MANUAL_LANGS)[number];

/** `JSON_PARSE` → `err-json-parse`; i18n-key codes share one anchor. */
export function errorCodeAnchor(code: string): string {
  if ((DOCUMENTED_ERROR_CODES as readonly string[]).includes(code)) {
    return `err-${code.toLowerCase().replace(/_/g, "-")}`;
  }
  if (code.startsWith("sync.passphrase_")) return "err-sync-passphrase";
  return LOCALIZED_ERROR_ANCHOR;
}

/** UI language → manual language (zh-TW reads the zh manual). */
export function manualLang(language: string | undefined): ManualLang {
  const base = (language ?? "en").toLowerCase().split(/[-_]/)[0];
  return (MANUAL_LANGS as readonly string[]).includes(base)
    ? (base as ManualLang)
    : "en";
}

/** Manual URL explaining `code` (docs/user-manual/<lang>/5-faq/5.5-errors.md). */
export function errorDocsUrl(code: string, language?: string): string {
  return `${MANUAL_REPO_URL}/${manualLang(language)}/5-faq/5.5-errors.md#${errorCodeAnchor(code)}`;
}

/** Text copied to the clipboard for bug reports. */
export function errorReportText(code: string, message: string): string {
  return `CC Switch error ${code}: ${message}`;
}

// ---- recent command errors -------------------------------------------------
//
// Most call sites toast `extractErrorMessage(err)` without passing the error
// object along. `invoke()` records every structured error here so the toast
// wrapper (`@/lib/toast`) can attach the code to the toast that shows it.

export interface RecordedError {
  code: string;
  /** Every text the UI may show for this error (message, localized variants). */
  texts: string[];
  at: number;
}

const RECENT_WINDOW_MS = 15_000;
const MAX_RECENT = 20;
let recent: RecordedError[] = [];

export function recordCommandError(
  error: { code: string; message: string; params?: Record<string, unknown> },
  now: number = Date.now(),
): void {
  const texts = [error.message, error.params?.en, error.params?.zh].filter(
    (t): t is string => typeof t === "string" && t.trim().length > 0,
  );
  if (texts.length === 0) return;
  recent = [
    ...recent.filter((e) => now - e.at < RECENT_WINDOW_MS),
    { code: error.code, texts, at: now },
  ].slice(-MAX_RECENT);
}

/**
 * Find (and consume) the most recent recorded error whose text appears in
 * `shown`. Returns its code, or undefined.
 */
export function takeRecentErrorCode(
  shown: string,
  now: number = Date.now(),
): string | undefined {
  if (!shown) return undefined;
  for (let i = recent.length - 1; i >= 0; i--) {
    const entry = recent[i];
    if (now - entry.at >= RECENT_WINDOW_MS) continue;
    if (entry.texts.some((t) => shown.includes(t))) {
      recent = recent.filter((_, j) => j !== i);
      return entry.code;
    }
  }
  return undefined;
}

/** Test helper. */
export function clearRecentErrors(): void {
  recent = [];
}
