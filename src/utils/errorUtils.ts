import i18n from "i18next";
import { CommandError, normalizeInvokeError } from "@/lib/tauri";

/**
 * Pick the UI-language variant of a backend `Localized` error (REF-03):
 * those carry `{ zh, en }` in `params`.
 */
const localizedCommandMessage = (error: CommandError): string | undefined => {
  const { zh, en } = error.params as { zh?: unknown; en?: unknown };
  if (typeof en !== "string" || typeof zh !== "string") return undefined;
  const lang = i18n.language ?? "en";
  return lang.startsWith("zh") ? zh : en;
};

/**
 * 从各种错误对象中提取错误信息
 * @param error 错误对象
 * @returns 提取的错误信息字符串
 */
export const extractErrorMessage = (rawError: unknown): string => {
  if (!rawError) return "";
  const error = normalizeInvokeError(rawError);
  if (typeof error === "string") {
    return error;
  }
  if (error instanceof CommandError) {
    return localizedCommandMessage(error) ?? error.message;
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
      const payloadObj = payload as Record<string, unknown>;
      const payloadCandidate =
        payloadObj.message ?? payloadObj.error ?? payloadObj.detail;
      if (typeof payloadCandidate === "string" && payloadCandidate.trim()) {
        return payloadCandidate;
      }
    }
  }

  return "";
};

const MCP_ERROR_KEYS: Record<string, string> = {
  MCP_ID_REQUIRED: "mcp.error.idRequired",
  MCP_SPEC_INVALID: "mcp.error.jsonInvalid",
  MCP_COMMAND_REQUIRED: "mcp.error.commandRequired",
  MCP_URL_REQUIRED: "mcp.wizard.urlRequired",
  MCP_CONFIG_PARSE: "mcp.error.tomlInvalid",
};

/**
 * Map a backend MCP error to an i18n message by its stable `code`
 * (REF-03; codes from `AppError::code()` / docs/dev/error-codes.md).
 * Returns "" for anything else so callers fall back to the raw detail.
 */
export const translateMcpBackendError = (
  error: unknown,
  t: (key: string, opts?: Record<string, unknown>) => string,
): string => {
  const normalized = normalizeInvokeError(error);
  if (!(normalized instanceof CommandError)) return "";
  const key = MCP_ERROR_KEYS[normalized.code];
  return key ? t(key) : "";
};
