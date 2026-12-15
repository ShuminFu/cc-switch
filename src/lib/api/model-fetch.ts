import { invoke } from "./invoke";
import type { TFunction } from "i18next";
import { toast } from "sonner";
import {
  extractErrorMessage,
  getCommandErrorInfo,
  translateCommandError,
} from "@/utils/errorUtils";

export interface FetchedModel {
  id: string;
  ownedBy: string | null;
}

/**
 * 从供应商获取可用模型列表
 *
 * 使用 OpenAI 兼容的 GET /v1/models 端点。优先用 `modelsUrl` 精确覆写；
 * 否则后端会对 baseURL 生成候选列表并按序尝试（含"剥离 /anthropic 等兼容子路径"兜底）。
 */
export async function fetchModelsForConfig(
  baseUrl: string,
  apiKey: string,
  isFullUrl?: boolean,
  modelsUrl?: string,
  customUserAgent?: string,
): Promise<FetchedModel[]> {
  return invoke("fetch_models_for_config", {
    baseUrl,
    apiKey,
    isFullUrl,
    modelsUrl,
    customUserAgent,
  });
}

/**
 * 获取 Codex OAuth (ChatGPT Plus/Pro 反代) 可用模型列表
 *
 * Codex OAuth 使用 ChatGPT 的 backend-api/codex 端点，不兼容普通 /v1/models。
 */
export async function fetchCodexOauthModels(
  accountId?: string | null,
): Promise<FetchedModel[]> {
  return invoke("get_codex_oauth_models", {
    accountId: accountId || null,
  });
}

/**
 * Toast message for each model-fetch error code the backend sends (CCS-239).
 * Other codes use the error's own i18n key, then the generic message.
 */
const FETCH_MODELS_ERROR_KEYS = new Map<string, string>([
  ["missing_api_key", "providerForm.fetchModelsNeedApiKey"],
  ["invalid_url", "providerForm.fetchModelsEndpointNotFound"],
  ["unauthorized", "providerForm.fetchModelsAuthFailed"],
  ["not_found", "providerForm.fetchModelsEndpointNotFound"],
  ["timeout", "providerForm.fetchModelsTimeout"],
  ["network", "providerForm.fetchModelsNetworkError"],
  ["parse", "providerForm.fetchModelsInvalidResponse"],
]);

/**
 * 根据错误类型显示对应的 toast 提示
 */
export function showFetchModelsError(
  err: unknown,
  t: TFunction,
  opts?: { hasApiKey: boolean; hasBaseUrl: boolean },
): void {
  // 前端预检：缺少必填字段
  if (opts && !opts.hasBaseUrl && !opts.hasApiKey) {
    toast.error(t("providerForm.fetchModelsNeedConfig"));
    return;
  }
  if (opts && !opts.hasApiKey) {
    toast.error(t("providerForm.fetchModelsNeedApiKey"));
    return;
  }
  if (opts && !opts.hasBaseUrl) {
    toast.error(t("providerForm.fetchModelsNeedEndpoint"));
    return;
  }

  // The backend names the failure by code; the text is never matched.
  const info = getCommandErrorInfo(err);
  const key = info && FETCH_MODELS_ERROR_KEYS.get(info.code);
  if (key) {
    toast.error(t(key));
    return;
  }
  // Any other HTTP status: name it, with the response excerpt below.
  const status = info?.params.status;
  if (info?.code === "http_status" && status != null) {
    const detail = info.params.detail;
    toast.error(
      t("providerForm.fetchModelsHttpError", { status }),
      typeof detail === "string" && detail
        ? { description: detail }
        : undefined,
    );
    return;
  }
  const byKey = translateCommandError(err, t);
  if (byKey) {
    toast.error(byKey);
    return;
  }

  // 通用兜底; a plain backend message (e.g. no ChatGPT account for Codex
  // OAuth) is shown below it.
  const reason = info?.code === "message" ? extractErrorMessage(err) : "";
  toast.error(
    t("providerForm.fetchModelsFailed"),
    reason ? { description: reason } : undefined,
  );
}
