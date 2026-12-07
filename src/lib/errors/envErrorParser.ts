/**
 * Structured errors returned by the env-conflict commands.
 *
 * The backend reports some failures as an unwrapped JSON string
 * `{"code":"…","context":{…}}` (the same shape as the skill errors) so that the
 * UI can show localized text instead of the raw message.
 */

/** A shell config line changed or disappeared since the conflicts were checked. */
export const ENV_CONFLICT_STALE = "ENV_CONFLICT_STALE";

export interface EnvError {
  code: string;
  context: Record<string, string>;
}

/** Parse a structured env error, or return null for any other error. */
export function parseEnvError(error: unknown): EnvError | null {
  const text =
    typeof error === "string"
      ? error
      : error instanceof Error
        ? error.message
        : null;
  if (!text) return null;
  try {
    const parsed: unknown = JSON.parse(text);
    if (
      parsed &&
      typeof parsed === "object" &&
      typeof (parsed as { code?: unknown }).code === "string"
    ) {
      const { code, context } = parsed as {
        code: string;
        context?: Record<string, string> | null;
      };
      return { code, context: context ?? {} };
    }
  } catch {
    // Not JSON: a plain error message.
  }
  return null;
}
