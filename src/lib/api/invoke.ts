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
  /** 子类别，如 `DATABASE` 错误的 SQLite 类别（`DATABASE_BUSY`、`CONSTRAINT`…） */
  readonly detail?: string;

  constructor(payload: {
    code: string;
    message: string;
    key?: string;
    en?: string;
    status?: number;
    detail?: string;
  }) {
    super(payload.message);
    this.name = "CommandError";
    this.code = payload.code;
    this.key = payload.key;
    this.en = payload.en;
    this.status = payload.status;
    this.detail = payload.detail;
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

/**
 * 解开 tauri-specta 生成的结果对象（REF-02）：成功返回数据，
 * 失败按与 `invoke` 相同的规则抛出（结构化错误为 `CommandError`）。
 */
export async function unwrap<T>(
  result: Promise<
    { status: "ok"; data: T } | { status: "error"; error: unknown }
  >,
): Promise<[T] extends [null] ? void : T> {
  const r = await result;
  if (r.status === "ok") return r.data as [T] extends [null] ? void : T;
  if (isErrorPayload(r.error)) {
    throw new CommandError(
      r.error as ConstructorParameters<typeof CommandError>[0],
    );
  }
  throw r.error;
}

/**
 * 与 `unwrap` 相同，但返回值使用调用方声明的手写类型（REF-02 迁移期）：
 * 命令名与参数仍由生成的绑定检查，只有返回类型尚未切到生成类型的地方使用。
 */
export async function unwrapAs<T>(
  result: Promise<
    { status: "ok"; data: unknown } | { status: "error"; error: unknown }
  >,
): Promise<T> {
  return (await unwrap(result)) as T;
}

/**
 * 手写的入参类型与生成类型尚未统一时的显式标记（REF-02 迁移期），
 * 方便日后逐个替换为生成类型。
 */
export const trustArg = <T>(value: unknown): T => value as T;

/**
 * specta 把 Rust 的 `HashMap` 导出为 `Partial<Record<…>>`；JSON 对象里不存在
 * `undefined` 值，所以收窄为 `Record` 是安全的（REF-02）。
 */
export const denseRecord = <V>(
  map: Partial<{ [key in string]: V }>,
): Record<string, V> => map as Record<string, V>;
