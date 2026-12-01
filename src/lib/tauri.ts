import { invoke as tauriInvoke, type InvokeArgs } from "@tauri-apps/api/core";
import { recordCommandError } from "@/lib/errors/errorCodes";
import { translateErrorCode } from "@/lib/errors/codedErrors";

/**
 * Structured error returned by backend commands that use `AppError`
 * (`{ code, message, params }`, REF-03).
 *
 * `toString()` returns the plain message so existing code that does
 * `String(error)` keeps showing the same text it showed for string errors.
 */
export class CommandError extends Error {
  readonly code: string;
  readonly params: Record<string, unknown>;

  constructor(code: string, message: string, params?: Record<string, unknown>) {
    super(message);
    this.name = "CommandError";
    this.code = code;
    this.params = params ?? {};
  }

  override toString(): string {
    return this.message;
  }
}

/** Convert a structured backend error payload into a `CommandError`. */
export function normalizeInvokeError(error: unknown): unknown {
  if (
    error &&
    typeof error === "object" &&
    !(error instanceof Error) &&
    typeof (error as { code?: unknown }).code === "string" &&
    typeof (error as { message?: unknown }).message === "string"
  ) {
    const { code, message, params } = error as {
      code: string;
      message: string;
      params?: Record<string, unknown>;
    };
    // QA-04: coded errors are shown in the UI language.
    const text = translateErrorCode(code, params) ?? message;
    return new CommandError(code, text, params);
  }
  return error;
}

/** Error code of a backend command error, if it carries one. */
export function getErrorCode(error: unknown): string | undefined {
  if (error instanceof CommandError) return error.code;
  const normalized = normalizeInvokeError(error);
  return normalized instanceof CommandError ? normalized.code : undefined;
}

/**
 * Single entry point for Tauri commands (FE-04). Wraps `@tauri-apps/api`
 * `invoke` and normalizes structured backend errors.
 */
export async function invoke<T>(
  cmd: string,
  args?: InvokeArgs,
  options?: Parameters<typeof tauriInvoke>[2],
): Promise<T> {
  try {
    return await tauriInvoke<T>(cmd, args, options);
  } catch (error) {
    const normalized = normalizeInvokeError(error);
    // DX-09: lets error toasts show the code of the error they display.
    if (normalized instanceof CommandError) recordCommandError(normalized);
    throw normalized;
  }
}
