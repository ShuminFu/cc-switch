import { useCallback, useEffect, useRef, useState } from "react";
import { useFetchModels } from "./hooks/useFetchModels";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  copilotGetModels,
  copilotGetModelsForAccount,
} from "@/lib/api/copilot";
import type { CopilotModel } from "@/lib/api/copilot";
import {
  fetchCodexOauthModels,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import type { ProviderCategory, ClaudeApiKeyField } from "@/types";
import { useFormMetaField } from "./adapters/useFormMetaField";
import {
  hasClaudeOneMMarker,
  setClaudeOneMMarker,
  stripClaudeOneMMarker,
  type ClaudeModelEnvField,
} from "./hooks/useModelState";
import {
  providerPresets,
  type TemplateValueConfig,
} from "@/config/claudeProviderPresets";
import { logger } from "@/lib/log";

interface EndpointCandidate {
  url: string;
}

export interface ClaudeFormFieldsProps {
  providerId?: string;
  // API Key
  shouldShowApiKey: boolean;
  apiKey: string;
  onApiKeyChange: (key: string) => void;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;

  // GitHub Copilot OAuth
  isCopilotPreset?: boolean;
  usesOAuth?: boolean;
  isCopilotAuthenticated?: boolean;

  // Codex OAuth (ChatGPT Plus/Pro)
  isCodexOauthPreset?: boolean;
  isCodexOauthAuthenticated?: boolean;

  // Template Values
  templateValueEntries: Array<[string, TemplateValueConfig]>;
  templateValues: Record<string, TemplateValueConfig>;
  templatePresetName: string;
  onTemplateValueChange: (key: string, value: string) => void;

  // Base URL
  shouldShowSpeedTest: boolean;
  baseUrl: string;
  onBaseUrlChange: (url: string) => void;
  isEndpointModalOpen: boolean;
  onEndpointModalToggle: (open: boolean) => void;
  onCustomEndpointsChange?: (endpoints: string[]) => void;
  showEndpointTools?: boolean;

  // Model Selector
  shouldShowModelSelector: boolean;
  claudeModel: string;
  defaultHaikuModel: string;
  defaultHaikuModelName: string;
  defaultSonnetModel: string;
  defaultSonnetModelName: string;
  defaultOpusModel: string;
  defaultOpusModelName: string;
  defaultFableModel: string;
  defaultFableModelName: string;
  subagentModel: string;
  onModelChange: (field: ClaudeModelEnvField, value: string) => void;

  // Speed Test Endpoints
  speedTestEndpoints: EndpointCandidate[];

  // Auth Field (ANTHROPIC_AUTH_TOKEN or ANTHROPIC_API_KEY). The value comes
  // from the form; the change handler also renames the env key.
  onApiKeyFieldChange: (field: ClaudeApiKeyField) => void;

  // REF-11: API format, auth field, managed account ids, fast mode, full-URL
  // mode, endpoint auto-select, user agent and request overrides are read
  // from the ProviderFormShell form (`formMeta`) via useFormContext.
}

type ModelRoleRow = {
  role: "sonnet" | "opus" | "fable" | "haiku" | "subagent";
  label: string;
  model: string;
  displayName?: string;
  modelField: ClaudeModelEnvField;
  displayNameField?: ClaudeModelEnvField;
  inputId: string;
  supportsOneM: boolean;
};

/** REF-26: state and handlers of `ClaudeFormFields`. */
export function useClaudeFormFieldsState({
  apiKey,
  isCopilotPreset,
  isCopilotAuthenticated,
  isCodexOauthPreset,
  isCodexOauthAuthenticated,
  baseUrl,
  claudeModel,
  defaultHaikuModel,
  defaultHaikuModelName,
  defaultSonnetModel,
  defaultSonnetModelName,
  defaultOpusModel,
  defaultOpusModelName,
  defaultFableModel,
  defaultFableModelName,
  subagentModel,
  onModelChange,
}: ClaudeFormFieldsProps) {
  const { t } = useTranslation();
  const [apiFormat, onApiFormatChange] = useFormMetaField(
    "formMeta.claude.apiFormat",
    "anthropic",
  );
  const [apiKeyField] = useFormMetaField(
    "formMeta.claude.apiKeyField",
    "ANTHROPIC_AUTH_TOKEN",
  );
  const [selectedGitHubAccountId, onGitHubAccountSelect] = useFormMetaField(
    "formMeta.claude.githubAccountId",
    null,
  );
  const [selectedCodexAccountId, onCodexAccountSelect] = useFormMetaField(
    "formMeta.claude.codexAccountId",
    null,
  );
  const [codexFastMode, onCodexFastModeChange] = useFormMetaField(
    "formMeta.claude.codexFastMode",
    false,
  );
  const [autoSelect, onAutoSelectChange] = useFormMetaField(
    "formMeta.endpointAutoSelect",
    true,
  );
  const [isFullUrl, onFullUrlChange] = useFormMetaField(
    "formMeta.proxy.isFullUrl",
    false,
  );
  const [customUserAgent, onCustomUserAgentChange] = useFormMetaField(
    "formMeta.proxy.customUserAgent",
    "",
  );
  const [localProxyHeadersOverride, onLocalProxyHeadersOverrideChange] =
    useFormMetaField("formMeta.proxy.headersOverride", "");
  const [localProxyBodyOverride, onLocalProxyBodyOverrideChange] =
    useFormMetaField("formMeta.proxy.bodyOverride", "");
  const hasRequestOverrides = Boolean(
    localProxyHeadersOverride.trim() || localProxyBodyOverride.trim(),
  );
  const hasAnyAdvancedValue = !!(
    claudeModel ||
    defaultHaikuModel ||
    defaultSonnetModel ||
    defaultOpusModel ||
    defaultFableModel ||
    subagentModel ||
    apiFormat !== "anthropic" ||
    apiKeyField !== "ANTHROPIC_AUTH_TOKEN" ||
    customUserAgent ||
    hasRequestOverrides
  );
  const [advancedExpanded, setAdvancedExpanded] = useState(hasAnyAdvancedValue);

  // 预设填充高级值后自动展开（仅从折叠→展开，不会自动折叠）
  useEffect(() => {
    if (hasAnyAdvancedValue) {
      setAdvancedExpanded(true);
    }
  }, [hasAnyAdvancedValue]);

  // Copilot 可用模型列表
  const [copilotModels, setCopilotModels] = useState<CopilotModel[]>([]);
  const [modelsLoading, setModelsLoading] = useState(false);
  const copilotModelsRequestRef = useRef(0);

  // Codex OAuth 可用模型列表
  const [codexOauthModels, setCodexOauthModels] = useState<FetchedModel[]>([]);
  const [codexOauthModelsLoading, setCodexOauthModelsLoading] = useState(false);
  const codexOauthModelsRequestRef = useRef(0);
  const fallbackUsesOneM = hasClaudeOneMMarker(claudeModel);

  // 通用模型获取（非 Copilot 供应商）

  const showModelFetchResult = useCallback(
    (count: number) => {
      if (count === 0) {
        toast.info(t("providerForm.fetchModelsEmpty"));
      } else {
        toast.success(t("providerForm.fetchModelsSuccess", { count }));
      }
    },
    [t],
  );

  const {
    fetchedModels,
    isFetching: isFetchingModels,
    fetchModels: fetchConfigModels,
  } = useFetchModels(
    { baseUrl, apiKey, isFullUrl, customUserAgent },
    { onFetched: (models) => showModelFetchResult(models.length) },
  );

  const handleFetchModels = useCallback(() => {
    // 当 baseURL 仍是某预设的默认值时，优先使用预设上的 modelsUrl 覆写
    // 避免多走一次失败的候选请求（如 DeepSeek 把 /models 挂在根，而不是 /anthropic 子路径下）
    const matchedPreset = providerPresets.find((p) => {
      const env = (p.settingsConfig as { env?: Record<string, string> })?.env;
      return env?.ANTHROPIC_BASE_URL === baseUrl;
    });
    fetchConfigModels({ modelsUrl: matchedPreset?.modelsUrl });
  }, [baseUrl, fetchConfigModels]);

  const handleFetchCopilotModels = useCallback(() => {
    if (!isCopilotAuthenticated) {
      toast.error(t("copilot.loginRequired"));
      return;
    }

    const requestId = copilotModelsRequestRef.current + 1;
    copilotModelsRequestRef.current = requestId;
    setModelsLoading(true);
    const fetchModels = selectedGitHubAccountId
      ? copilotGetModelsForAccount(selectedGitHubAccountId)
      : copilotGetModels();

    fetchModels
      .then((models) => {
        if (copilotModelsRequestRef.current !== requestId) return;
        setCopilotModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (copilotModelsRequestRef.current !== requestId) return;
        logger.warn("[Copilot] Failed to fetch models:", err);
        toast.error(t("copilot.loadModelsFailed"));
      })
      .finally(() => {
        if (copilotModelsRequestRef.current === requestId) {
          setModelsLoading(false);
        }
      });
  }, [
    isCopilotAuthenticated,
    selectedGitHubAccountId,
    showModelFetchResult,
    t,
  ]);

  const handleFetchCodexOauthModels = useCallback(() => {
    if (!isCodexOauthAuthenticated) {
      toast.error(t("codexOauth.loginRequired"));
      return;
    }

    const requestId = codexOauthModelsRequestRef.current + 1;
    codexOauthModelsRequestRef.current = requestId;
    setCodexOauthModelsLoading(true);
    fetchCodexOauthModels(selectedCodexAccountId)
      .then((models) => {
        if (codexOauthModelsRequestRef.current !== requestId) return;
        setCodexOauthModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (codexOauthModelsRequestRef.current !== requestId) return;
        logger.warn("[CodexOAuth] Failed to fetch models:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (codexOauthModelsRequestRef.current === requestId) {
          setCodexOauthModelsLoading(false);
        }
      });
  }, [
    isCodexOauthAuthenticated,
    selectedCodexAccountId,
    showModelFetchResult,
    t,
  ]);

  useEffect(() => {
    copilotModelsRequestRef.current += 1;
    setCopilotModels([]);
    setModelsLoading(false);
  }, [isCopilotPreset, isCopilotAuthenticated, selectedGitHubAccountId]);

  useEffect(() => {
    codexOauthModelsRequestRef.current += 1;
    setCodexOauthModels([]);
    setCodexOauthModelsLoading(false);
  }, [isCodexOauthPreset, isCodexOauthAuthenticated, selectedCodexAccountId]);

  const modelFetchLoading = isCopilotPreset
    ? modelsLoading
    : isCodexOauthPreset
      ? codexOauthModelsLoading
      : isFetchingModels;
  const handleModelFetchClick = isCopilotPreset
    ? handleFetchCopilotModels
    : isCodexOauthPreset
      ? handleFetchCodexOauthModels
      : handleFetchModels;

  // 模型输入框：支持手动输入 + 下拉选择
  const modelRoleRows: ModelRoleRow[] = [
    {
      role: "sonnet",
      label: t("providerForm.modelRoleSonnet"),
      model: defaultSonnetModel,
      displayName: defaultSonnetModelName,
      modelField: "ANTHROPIC_DEFAULT_SONNET_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
      inputId: "claudeDefaultSonnetModel",
      supportsOneM: true,
    },
    {
      role: "opus",
      label: t("providerForm.modelRoleOpus"),
      model: defaultOpusModel,
      displayName: defaultOpusModelName,
      modelField: "ANTHROPIC_DEFAULT_OPUS_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
      inputId: "claudeDefaultOpusModel",
      supportsOneM: true,
    },
    {
      role: "fable",
      label: t("providerForm.modelRoleFable"),
      model: defaultFableModel,
      displayName: defaultFableModelName,
      modelField: "ANTHROPIC_DEFAULT_FABLE_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
      inputId: "claudeDefaultFableModel",
      supportsOneM: true,
    },
    {
      role: "haiku",
      label: t("providerForm.modelRoleHaiku"),
      model: defaultHaikuModel,
      displayName: defaultHaikuModelName,
      modelField: "ANTHROPIC_DEFAULT_HAIKU_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
      inputId: "claudeDefaultHaikuModel",
      supportsOneM: false,
    },
    {
      role: "subagent",
      label: t("providerForm.modelRoleSubagent"),
      model: subagentModel,
      modelField: "CLAUDE_CODE_SUBAGENT_MODEL",
      inputId: "claudeCodeSubagentModel",
      supportsOneM: true,
    },
  ];

  const handleRoleModelChange = (row: ModelRoleRow, value: string) => {
    const oldModelBase = stripClaudeOneMMarker(row.model).trim();
    const normalizedValue = row.supportsOneM
      ? value
      : stripClaudeOneMMarker(value);
    const nextModelBase = stripClaudeOneMMarker(normalizedValue).trim();
    const displayName = row.displayName?.trim() ?? "";
    const shouldSyncDisplayName = !displayName || displayName === oldModelBase;
    onModelChange(row.modelField, normalizedValue);
    if (row.displayNameField && shouldSyncDisplayName) {
      onModelChange(row.displayNameField, nextModelBase);
    }
  };

  const handleRoleOneMChange = (row: ModelRoleRow, enabled: boolean) => {
    if (!row.supportsOneM) return;
    handleRoleModelChange(row, setClaudeOneMMarker(row.model, enabled));
  };

  return {
    apiFormat,
    onApiFormatChange,
    apiKeyField,
    selectedGitHubAccountId,
    onGitHubAccountSelect,
    selectedCodexAccountId,
    onCodexAccountSelect,
    codexFastMode,
    onCodexFastModeChange,
    autoSelect,
    onAutoSelectChange,
    isFullUrl,
    onFullUrlChange,
    customUserAgent,
    onCustomUserAgentChange,
    localProxyHeadersOverride,
    onLocalProxyHeadersOverrideChange,
    localProxyBodyOverride,
    onLocalProxyBodyOverrideChange,
    advancedExpanded,
    setAdvancedExpanded,
    copilotModels,
    modelsLoading,
    codexOauthModels,
    codexOauthModelsLoading,
    fallbackUsesOneM,
    fetchedModels,
    isFetchingModels,
    modelFetchLoading,
    handleModelFetchClick,
    modelRoleRows,
    handleRoleModelChange,
    handleRoleOneMChange,
  };
}

export type UseClaudeFormFieldsStateResult = ReturnType<
  typeof useClaudeFormFieldsState
>;
