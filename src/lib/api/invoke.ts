import {
  invoke as tauriInvoke,
  type InvokeArgs,
  type InvokeOptions,
} from "@tauri-apps/api/core";

/**
 * 后端 `AppError` 的结构化形式（REF-01）：`code` 是稳定的错误码，
 * `message` 与旧版字符串错误完全相同。
 */
export class CommandError extends Error {
  readonly code: string;
  /** `Localized` 错误的 i18n key */
  readonly key?: string;
  /** `Localized` 错误的英文文案 */
  readonly en?: string;
  /** `HttpStatus` 错误的状态码 */
  readonly status?: number;

  constructor(payload: {
    code: string;
    message: string;
    key?: string;
    en?: string;
    status?: number;
  }) {
    super(payload.message);
    this.name = "CommandError";
    this.code = payload.code;
    this.key = payload.key;
    this.en = payload.en;
    this.status = payload.status;
  }

  /** 与旧的字符串错误保持一致：`String(err)` 只得到消息本身 */
  override toString(): string {
    return this.message;
  }
}

const isErrorPayload = (
  value: unknown,
): value is { code: string; message: string } =>
  typeof value === "object" &&
  value !== null &&
  typeof (value as { code?: unknown }).code === "string" &&
  typeof (value as { message?: unknown }).message === "string";

/** 后端错误是否为指定错误码 */
export const isAppError = (error: unknown, code: string): boolean =>
  error instanceof CommandError && error.code === code;

/**
 * `invoke` 包装：结构化的后端错误抛出为 `CommandError`；
 * 仍返回字符串错误的命令保持原样（逐步迁移，REF-01）。
 */
export async function invoke<T>(
  cmd: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
): Promise<T> {
  try {
    return await tauriInvoke<T>(cmd, args, options);
  } catch (error) {
    if (isErrorPayload(error)) {
      throw new CommandError(error);
    }
    throw error;
  }
}
