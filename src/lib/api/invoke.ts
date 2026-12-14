import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { extractErrorMessage, parseStructuredError } from "@/utils/errorUtils";

export type { StructuredCommandError } from "@/utils/errorUtils";

type InvokeArgs = Parameters<typeof tauriInvoke>[1];
type InvokeOptions = Parameters<typeof tauriInvoke>[2];

/**
 * Error thrown for every rejected Tauri command.
 *
 * Backend commands reject with plain strings (see `AppError` serialization),
 * so `error.message` on the raw rejection is undefined and failure toasts end
 * up blank. Wrapping keeps the backend text in `message` and the raw value in
 * `cause`.
 */
export class CommandError extends Error {
  readonly command: string;
  /** The raw rejection value from Tauri. */
  readonly cause: unknown;
  /** Structured backend error fields (`CommandError` in src-tauri/src/error.rs). */
  readonly code?: string;
  readonly key?: string;
  readonly params?: Record<string, unknown>;

  constructor(command: string, message: string, options?: { cause?: unknown }) {
    super(message);
    this.name = "CommandError";
    this.command = command;
    this.cause = options?.cause;
    const structured = parseStructuredError(options?.cause);
    if (structured) {
      this.code = structured.code;
      this.key = structured.key;
      this.params = structured.params;
    }
  }

  // `String(error)` / template literals show the backend text, as they did
  // when the rejection was a plain string.
  override toString(): string {
    return this.message;
  }
}

/**
 * The only entry point to `@tauri-apps/api/core`'s `invoke` for the API layer
 * and hooks: rejections are always normalized into {@link CommandError}.
 */
export async function invokeCommand<T>(
  command: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
): Promise<T> {
  try {
    return await tauriInvoke<T>(command, args, options);
  } catch (raw) {
    if (raw instanceof CommandError) throw raw;
    throw new CommandError(command, extractErrorMessage(raw) || command, {
      cause: raw,
    });
  }
}

export { invokeCommand as invoke };
