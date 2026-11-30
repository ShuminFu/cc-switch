import { useState, useCallback, useEffect } from "react";
import { useCodexTomlEditor, useCodexTomlFields } from "@/hooks/useCodexToml";
import { normalizeTomlText } from "@/utils/textNormalization";
import type { CodexCatalogModel } from "@/types";
import { asRecord, isRecord } from "@/utils/typeGuards";

interface UseCodexConfigStateProps {
  initialData?: {
    settingsConfig?: Record<string, unknown>;
  };
}

// auth.json 缺 OPENAI_API_KEY 时回退到 config.toml 的 experimental_bearer_token
// (Mobile 兼容形态：保留 ChatGPT 登录态但用第三方 token)
function authApiKey(
  authObj: { OPENAI_API_KEY?: unknown } | null | undefined,
): string {
  return authObj && typeof authObj.OPENAI_API_KEY === "string"
    ? authObj.OPENAI_API_KEY
    : "";
}

/**
 * 管理 Codex 配置状态
 * Codex 配置包含两部分：auth.json (JSON) 和 config.toml (TOML 字符串)
 */
export function useCodexConfigState({ initialData }: UseCodexConfigStateProps) {
  const [codexAuth, setCodexAuthState] = useState("");
  const [codexConfig, setCodexConfigState] = useState("");
  const [codexApiKey, setCodexApiKey] = useState("");
  const [codexBaseUrl, setCodexBaseUrl] = useState("");
  const [codexModel, setCodexModel] = useState("");
  const [codexCatalogModels, setCodexCatalogModels] = useState<
    CodexCatalogModel[]
  >([]);
  const [codexAuthError, setCodexAuthError] = useState("");

  // REF-17: config.toml fields are read and edited by the backend
  // (toml_edit). Field inputs keep their own state; edits reach the TOML
  // through a serial queue that waits while the user's TOML does not parse.
  const tomlEditor = useCodexTomlEditor(codexConfig, setCodexConfigState);
  const { fields: tomlFields, fieldsText: tomlFieldsText } = useCodexTomlFields(
    codexConfig,
    { debounceMs: 150 },
  );
  // Fields of the current text only, and only once no field edit is still
  // on its way into it (a stale read would overwrite what the user typed).
  const currentTomlFields =
    tomlFieldsText === codexConfig && !tomlEditor.isBusy()
      ? tomlFields
      : undefined;

  // 初始化 Codex 配置（编辑模式）
  useEffect(() => {
    if (!initialData) return;

    const config = initialData.settingsConfig;
    if (isRecord(config)) {
      // 设置 auth.json
      const auth = config.auth || {};
      setCodexAuthState(JSON.stringify(auth, null, 2));

      // 设置 config.toml
      const configStr = typeof config.config === "string" ? config.config : "";
      setCodexConfigState(configStr);

      const modelCatalog = asRecord(config.modelCatalog);
      const rawCatalogModels: unknown[] = Array.isArray(modelCatalog.models)
        ? modelCatalog.models
        : [];
      setCodexCatalogModels(
        rawCatalogModels
          .map((rawItem): CodexCatalogModel => {
            const item = asRecord(rawItem);
            // 隐藏字段（原生 Responses profile 用）不在行 UI 暴露，但必须 load→save
            // 原样保留，否则编辑保存 MiMo/MiniMax 等会丢官方 base_instructions、
            // 并行工具、图像模态。DB SSOT 为 camelCase、live 反解兜底可能为 snake_case，
            // 双格式兼容（与 displayName/contextWindow 一致）。
            const supportsParallelToolCalls =
              typeof item.supportsParallelToolCalls === "boolean"
                ? item.supportsParallelToolCalls
                : typeof item.supports_parallel_tool_calls === "boolean"
                  ? item.supports_parallel_tool_calls
                  : undefined;
            const inputModalities = Array.isArray(item.inputModalities)
              ? item.inputModalities
              : Array.isArray(item.input_modalities)
                ? item.input_modalities
                : undefined;
            const baseInstructions =
              typeof item.baseInstructions === "string"
                ? item.baseInstructions
                : typeof item.base_instructions === "string"
                  ? item.base_instructions
                  : undefined;
            return {
              model: typeof item.model === "string" ? item.model : "",
              displayName:
                typeof item.displayName === "string"
                  ? item.displayName
                  : typeof item.display_name === "string"
                    ? item.display_name
                    : "",
              contextWindow:
                typeof item.contextWindow === "string" ||
                typeof item.contextWindow === "number"
                  ? item.contextWindow
                  : typeof item.context_window === "string" ||
                      typeof item.context_window === "number"
                    ? item.context_window
                    : "",
              ...(supportsParallelToolCalls !== undefined
                ? { supportsParallelToolCalls }
                : {}),
              ...(inputModalities ? { inputModalities } : {}),
              ...(baseInstructions ? { baseInstructions } : {}),
            };
          })
          .filter((item: CodexCatalogModel) => item.model.trim()),
      );
      // Base URL / model / token fallback follow from the TOML read below.
    }
  }, [initialData]);

  // 与 TOML 配置保持 Base URL / 默认模型（顶层 model 键）同步
  useEffect(() => {
    if (!currentTomlFields) return;
    const baseUrl = currentTomlFields.baseUrl ?? "";
    const model = currentTomlFields.model ?? "";
    setCodexBaseUrl((prev) => (prev === baseUrl ? prev : baseUrl));
    setCodexModel((prev) => (prev === model ? prev : model));
  }, [currentTomlFields]);

  // 获取 API Key（从 auth JSON）
  const getCodexAuthApiKey = useCallback((authString: string): string => {
    try {
      const auth = JSON.parse(authString || "{}");
      return typeof auth.OPENAI_API_KEY === "string" ? auth.OPENAI_API_KEY : "";
    } catch {
      return "";
    }
  }, []);

  // 从 codexAuth 中提取并同步 API Key
  useEffect(() => {
    let parsed: { OPENAI_API_KEY?: unknown } | null = null;
    try {
      parsed = JSON.parse(codexAuth || "{}");
    } catch {
      parsed = null;
    }
    let extractedKey = authApiKey(parsed);
    if (!extractedKey) {
      // Fall back to the TOML bearer token; wait for the read of this text.
      if (codexConfig.trim() && !currentTomlFields) return;
      extractedKey = currentTomlFields?.experimentalBearerToken ?? "";
    }
    setCodexApiKey((prev) => (prev === extractedKey ? prev : extractedKey));
  }, [codexAuth, codexConfig, currentTomlFields]);

  // 验证 Codex Auth JSON
  const validateCodexAuth = useCallback((value: string): string => {
    if (!value.trim()) return "";
    try {
      const parsed = JSON.parse(value);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        return "Auth JSON must be an object";
      }
      return "";
    } catch {
      return "Invalid JSON format";
    }
  }, []);

  // 设置 auth 并验证
  const setCodexAuth = useCallback(
    (value: string) => {
      setCodexAuthState(value);
      setCodexAuthError(validateCodexAuth(value));
    },
    [validateCodexAuth],
  );

  // 设置 config (支持函数更新)
  const setCodexConfig = useCallback(
    (value: string | ((prev: string) => string)) => {
      setCodexConfigState((prev) =>
        typeof value === "function"
          ? (value as (input: string) => string)(prev)
          : value,
      );
    },
    [],
  );

  // 处理 Codex API Key 输入并写回 auth.json
  // 同步: 若 config.toml 当前含 experimental_bearer_token (Mobile 兼容形态),
  // 也一并更新/清除——否则用户清空输入框会被 bearer token 的 fallback 又填回去
  const handleCodexApiKeyChange = useCallback(
    (key: string) => {
      const trimmed = key.trim();
      setCodexApiKey(trimmed);
      try {
        const auth = JSON.parse(codexAuth || "{}");
        auth.OPENAI_API_KEY = trimmed;
        setCodexAuth(JSON.stringify(auth, null, 2));
      } catch {
        // ignore
      }
      // Only rewrites a config that already carries the token.
      tomlEditor.apply([{ op: "setBearerToken", value: trimmed }]);
    },
    [codexAuth, setCodexAuth, tomlEditor],
  );

  // 处理 Codex Base URL 变化
  const handleCodexBaseUrlChange = useCallback(
    (url: string) => {
      const sanitized = url.trim();
      setCodexBaseUrl(sanitized);
      tomlEditor.apply([{ op: "setBaseUrl", value: sanitized }]);
    },
    [tomlEditor],
  );

  // 处理默认模型变化（写回 TOML 顶层 model；清空则删掉该行，交回 Codex 内置默认）
  // 剥控制字符：值可能来自 /models 下拉（远端数据），换行等会破坏单行 TOML 语义
  const handleCodexModelChange = useCallback(
    (model: string) => {
      // eslint-disable-next-line no-control-regex -- intentionally strips/escapes control characters
      const sanitized = model.replace(/[\u0000-\u001f\u007f]/g, "").trim();
      setCodexModel(sanitized);
      tomlEditor.apply([{ op: "setModel", value: sanitized }]);
    },
    [tomlEditor],
  );

  // 处理 config 变化（Base URL 等字段随后由 TOML 读取同步）
  const handleCodexConfigChange = useCallback(
    (value: string) => {
      // 归一化中文/全角/弯引号，避免 TOML 解析报错
      setCodexConfig(normalizeTomlText(value));
    },
    [setCodexConfig],
  );

  // 重置配置（用于预设切换）
  const resetCodexConfig = useCallback(
    (
      auth: Record<string, unknown>,
      config: string,
      modelCatalogModels: CodexCatalogModel[] = [],
    ) => {
      // Field edits queued for the old text must not land in the new one.
      tomlEditor.cancel();
      const authString = JSON.stringify(auth, null, 2);
      setCodexAuth(authString);
      setCodexConfig(config);
      setCodexCatalogModels(modelCatalogModels);
      // Base URL / API key fallback follow from the TOML read.
      setCodexBaseUrl("");
      setCodexApiKey(authApiKey(auth));
    },
    [setCodexAuth, setCodexConfig, setCodexCatalogModels, tomlEditor],
  );

  return {
    codexAuth,
    codexConfig,
    codexApiKey,
    codexBaseUrl,
    codexModel,
    codexCatalogModels,
    codexAuthError,
    /** Serial backend editor of `codexConfig` (REF-17). */
    codexTomlEditor: tomlEditor,
    setCodexAuth,
    setCodexConfig,
    setCodexCatalogModels,
    handleCodexApiKeyChange,
    handleCodexBaseUrlChange,
    handleCodexModelChange,
    handleCodexConfigChange,
    resetCodexConfig,
    getCodexAuthApiKey,
    validateCodexAuth,
  };
}
