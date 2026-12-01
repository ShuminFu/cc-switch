/**
 * Backend error helpers (CCS-129).
 *
 * Errors with a stable code arrive from Tauri commands as strings of the
 * form `"[<code>] <message>"` (see `AppError` in `src-tauri/src/error.rs`),
 * e.g. `"[mcp.id_empty] …"` or `"[sync.wrong_passphrase] …"`. Frontend-side
 * validation errors (`TomlConfigError` in `tomlUtils.ts`) use the same
 * format. Use:
 *
 * - `extractErrorMessage(error)` for display text (code prefix stripped),
 * - `extractErrorCode(error)` to branch on the code,
 * - `translateBackendError(error, t)` to get localized text for known codes.
 *
 * Never match on message text: messages are not a stable contract.
 */

// Lowercase only: upper-case markers such as "[SYNC_CONFLICT]" are not codes.
const CODE_PREFIX = /^\[([a-z0-9_.-]+)\]\s+/;

/** Raw message string from any error-ish value (no prefix handling). */
const rawErrorMessage = (error: unknown): string => {
  if (!error) return "";
  if (typeof error === "string") {
    return error;
  }
  if (error instanceof Error && error.message.trim()) {
    return error.message;
  }

  if (typeof error === "object") {
    const errObject = error as Record<string, unknown>;

    const candidate = errObject.message ?? errObject.error ?? errObject.detail;
    if (typeof candidate === "string" && candidate.trim()) {
      return candidate;
    }

    const payload = errObject.payload;
    if (typeof payload === "string" && payload.trim()) {
      return payload;
    }
    if (payload && typeof payload === "object") {
      const payloadObj: Record<string, unknown> = Object.fromEntries(
        Object.entries(payload),
      );
      const payloadCandidate =
        payloadObj.message ?? payloadObj.error ?? payloadObj.detail;
      if (typeof payloadCandidate === "string" && payloadCandidate.trim()) {
        return payloadCandidate;
      }
    }
  }

  return "";
};

/** Split a backend error into its stable code (if any) and display message. */
export const parseBackendError = (
  error: unknown,
): { code?: string; message: string } => {
  const raw = rawErrorMessage(error);
  const match = CODE_PREFIX.exec(raw);
  if (!match) return { message: raw };
  return { code: match[1], message: raw.slice(match[0].length) };
};

/**
 * 从各种错误对象中提取错误信息（去掉 `[code]` 前缀）
 * @param error 错误对象
 * @returns 提取的错误信息字符串
 */
export const extractErrorMessage = (error: unknown): string =>
  parseBackendError(error).message;

/** Stable error code of a backend/validation error, if it carries one. */
export const extractErrorCode = (error: unknown): string | undefined =>
  parseBackendError(error).code;

/** Error code → i18n key. Codes are defined by the backend (`AppError`). */
export const ERROR_CODE_I18N_KEYS: Readonly<Record<string, string>> = {
  // MCP (backend: claude_mcp.rs, gemini_mcp.rs, mcp/*.rs)
  "mcp.id_empty": "mcp.error.idRequired",
  "mcp.invalid": "mcp.error.jsonInvalid",
  "mcp.spec_not_object": "mcp.error.jsonInvalid",
  "mcp.entry_invalid": "mcp.error.jsonInvalid",
  "mcp.type_invalid": "mcp.error.jsonInvalid",
  "mcp.command_missing": "mcp.error.commandRequired",
  "mcp.url_missing": "mcp.wizard.urlRequired",
  "mcp.config_parse_failed": "mcp.error.tomlInvalid",
  // TOML editor validation (frontend: tomlUtils.ts)
  "toml.empty": "mcp.error.tomlInvalid",
  "toml.unrecognized": "mcp.error.tomlInvalid",
  "toml.not_object": "mcp.error.tomlInvalid",
  "toml.unsupported_type": "mcp.error.tomlInvalid",
  "toml.command_missing": "mcp.error.commandRequired",
  "toml.url_missing": "mcp.wizard.urlRequired",
  // End-to-end sync encryption (backend: services/sync_crypto.rs)
  "sync.wrong_passphrase": "settings.syncEncryption.errors.wrongPassphrase",
  "sync.passphrase_required":
    "settings.syncEncryption.errors.passphraseRequired",
  "sync.decrypt_failed": "settings.syncEncryption.errors.decryptFailed",
  "sync.passphrase_too_short": "settings.syncEncryption.errors.tooShort",
  // Authenticated sync (backend: services/sync_engine.rs, CCS-403/404)
  "sync.passphrase_mismatch":
    "settings.syncEncryption.errors.passphraseMismatch",
  "sync.remote_unencrypted": "settings.syncEncryption.errors.remoteUnencrypted",
  "sync.manifest_auth_failed":
    "settings.syncEncryption.errors.manifestAuthFailed",
  // Cross-version sync (backend: services/sync_engine.rs, CCS-521)
  "sync.remote_schema_newer": "settings.syncConflict.remoteSchemaNewer",
  // Database backups (backend: database/backup.rs, CCS-523)
  "backup.name_invalid": "settings.backupManager.invalidName",
};

/**
 * Display text of any backend error: the localized text of a known code,
 * else the message without its `[code]` prefix.
 */
export const backendErrorText = (
  error: unknown,
  t: (key: string, opts?: Record<string, unknown>) => string,
): string => translateBackendError(error, t) || extractErrorMessage(error);

/**
 * Localized text for a known error code, or "" when the error has no
 * (known) code so callers can fall back to `extractErrorMessage`.
 */
export const translateBackendError = (
  error: unknown,
  t: (key: string, opts?: Record<string, unknown>) => string,
): string => {
  const code = extractErrorCode(error);
  const key = code ? ERROR_CODE_I18N_KEYS[code] : undefined;
  return key ? t(key) : "";
};

/**
 * MCP-specific alias kept for existing call sites; maps by error code only.
 */
export const translateMcpBackendError = translateBackendError;
