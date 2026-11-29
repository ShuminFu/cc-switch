import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import { resolveManagedAccountId } from "@/lib/authBinding";
import type { ClaudeApiFormat, ClaudeApiKeyField } from "@/types";
import {
  applyTemplateValues,
  hasApiKeyField,
} from "@/utils/providerConfigUtils";
import { ClaudeFormFields } from "../ClaudeFormFields";
import { CommonConfigEditor } from "../CommonConfigEditor";
import {
  useApiKeyLink,
  useApiKeyState,
  useBaseUrlState,
  useCodexOauth,
  useCommonConfigSnippet,
  useCopilotAuth,
  useModelState,
  useSpeedTestEndpoints,
  useTemplateValues,
} from "../hooks";
import {
  initialProxyRequestFormMeta,
  type ClaudeFormMeta,
  type ProviderFormMeta,
} from "./formSchema";
import {
  presetFormValues,
  SettingsConfigErrorField,
  useProxyRequestSettings,
} from "./shared";
import type {
  ProviderFormAdapterContext,
  ProviderFormAppAdapter,
  ProviderFormInitialData,
} from "./types";

function initialApiKeyField(
  initialData: ProviderFormInitialData | undefined,
): ClaudeApiKeyField {
  if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
  // Infer from existing config env
  const env = initialData?.settingsConfig?.env as
    | Record<string, unknown>
    | undefined;
  if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
  return "ANTHROPIC_AUTH_TOKEN";
}

/** REF-11: the Claude `formMeta` sections, from the stored meta. */
export function initialClaudeFormMeta(
  initialData: ProviderFormInitialData | undefined,
): Partial<ProviderFormMeta> {
  const meta = initialData?.meta;
  return {
    proxy: initialProxyRequestFormMeta(initialData),
    claude: {
      apiFormat: meta?.apiFormat ?? "anthropic",
      apiKeyField: initialApiKeyField(initialData),
      githubAccountId: resolveManagedAccountId(meta, "github_copilot"),
      codexAccountId: resolveManagedAccountId(meta, "codex_oauth"),
      codexFastMode: meta?.codexFastMode ?? false,
    },
  };
}

const DEFAULT_CLAUDE_FORM_META: ClaudeFormMeta = {
  apiFormat: "anthropic",
  apiKeyField: "ANTHROPIC_AUTH_TOKEN",
  githubAccountId: null,
  codexAccountId: null,
  codexFastMode: false,
};

/**
 * REF-10: the Claude slice of ProviderForm: env quick-edit fields, model
 * mapping, API format / key field, template presets, managed auth
 * (GitHub Copilot / Codex OAuth), local proxy options and the common
 * config snippet.
 */
export function useClaudeFormAdapter({
  form,
  providerId,
  isEditMode,
  initialData,
  category,
  selectedPresetId,
  presetEntries,
}: ProviderFormAdapterContext): ProviderFormAppAdapter<ProviderPreset> {
  const { t } = useTranslation();
  const meta = initialData?.meta;
  const isOfficial = category === "official";
  const settingsConfig = form.getValues("settingsConfig");

  const handleSettingsConfigChange = useCallback(
    (config: string) => form.setValue("settingsConfig", config),
    [form],
  );

  // REF-11: the meta mirrors live in the form (`formMeta.claude`).
  const claudeMeta = form.watch("formMeta.claude") ?? DEFAULT_CLAUDE_FORM_META;
  const setClaudeMeta = useCallback(
    <K extends keyof ClaudeFormMeta>(key: K, value: ClaudeFormMeta[K]) =>
      form.setValue(`formMeta.claude.${key}`, value as never),
    [form],
  );
  const {
    apiKeyField,
    apiFormat,
    githubAccountId: selectedGitHubAccountId,
    codexAccountId: selectedCodexAccountId,
    codexFastMode,
  } = claudeMeta;
  const setApiFormat = (format: ClaudeApiFormat) =>
    setClaudeMeta("apiFormat", format);
  const setSelectedGitHubAccountId = (id: string | null) =>
    setClaudeMeta("githubAccountId", id);
  const setSelectedCodexAccountId = (id: string | null) =>
    setClaudeMeta("codexAccountId", id);
  const setCodexFastMode = (enabled: boolean) =>
    setClaudeMeta("codexFastMode", enabled);
  const proxySettings = useProxyRequestSettings(form);

  const {
    apiKey,
    handleApiKeyChange,
    showApiKey: shouldShowApiKey,
  } = useApiKeyState({
    initialConfig: settingsConfig,
    onConfigChange: handleSettingsConfigChange,
    selectedPresetId,
    category,
    appType: "claude",
    apiKeyField,
  });

  const { baseUrl, handleClaudeBaseUrlChange } = useBaseUrlState({
    appType: "claude",
    category,
    settingsConfig,
    codexConfig: "",
    onSettingsConfigChange: handleSettingsConfigChange,
    onCodexConfigChange: () => {},
  });

  const models = useModelState({
    settingsConfig,
    onConfigChange: handleSettingsConfigChange,
  });

  const handleApiKeyFieldChange = useCallback(
    (field: ClaudeApiKeyField) => {
      const prev =
        form.getValues("formMeta.claude.apiKeyField") ?? "ANTHROPIC_AUTH_TOKEN";
      setClaudeMeta("apiKeyField", field);

      // Swap the env key name in settingsConfig
      try {
        const config = JSON.parse(form.getValues("settingsConfig") || "{}");
        if (config?.env && prev in config.env) {
          const value = config.env[prev];
          delete config.env[prev];
          config.env[field] = value;
          form.setValue("settingsConfig", JSON.stringify(config, null, 2));
        }
      } catch {
        // ignore parse errors during editing
      }
    },
    [form, setClaudeMeta],
  );

  // Managed auth: GitHub Copilot and Codex OAuth (ChatGPT Plus/Pro 反代)
  const { isAuthenticated: isCopilotAuthenticated } = useCopilotAuth();
  const { isAuthenticated: isCodexOauthAuthenticated } = useCodexOauth();

  const {
    templateValues,
    templateValueEntries,
    selectedPreset: templatePreset,
    handleTemplateValueChange,
    validateTemplateValues,
  } = useTemplateValues({
    selectedPresetId,
    presetEntries,
    settingsConfig,
    onConfigChange: handleSettingsConfigChange,
  });

  const commonConfig = useCommonConfigSnippet({
    settingsConfig,
    onConfigChange: handleSettingsConfigChange,
    initialData,
    initialEnabled: meta?.commonConfigEnabled,
    selectedPresetId: selectedPresetId ?? undefined,
    enabled: true,
  });
  const [isCommonConfigModalOpen, setIsCommonConfigModalOpen] = useState(false);

  const apiKeyLink = useApiKeyLink({
    appId: "claude",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const speedTestEndpoints = useSpeedTestEndpoints({
    appId: "claude",
    selectedPresetId,
    presetEntries,
    baseUrl,
    codexBaseUrl: "",
    initialData,
  });

  const isCopilotProvider =
    templatePreset?.providerType === "github_copilot" ||
    meta?.providerType === "github_copilot" ||
    baseUrl.includes("githubcopilot.com");
  const isCodexOauthProvider =
    templatePreset?.providerType === "codex_oauth" ||
    meta?.providerType === "codex_oauth";

  return {
    showAdvancedConfig: true,

    validate: () => {
      // 模板变量未填：A 类（空值）
      const leadingIssues: string[] = [];
      if (templateValueEntries.length > 0) {
        const validation = validateTemplateValues();
        if (!validation.isValid && validation.missingField) {
          leadingIssues.push(
            t("providerForm.fillParameter", {
              label: validation.missingField.label,
            }),
          );
        }
      }

      // OAuth 未登录：B 类（token 根本不存在，保存了也没法建立）
      if (isCopilotProvider && !isCopilotAuthenticated) {
        return { error: t("copilot.loginRequired"), leadingIssues, issues: [] };
      }
      if (isCodexOauthProvider && !isCodexOauthAuthenticated) {
        return {
          error: t("codexOauth.loginRequired"),
          leadingIssues,
          issues: [],
        };
      }

      // 非官方供应商端点 / API Key 空：A 类
      // cloud_provider（如 Bedrock）通过模板变量处理认证，跳过通用校验
      const issues: string[] = [];
      if (!isOfficial && category !== "cloud_provider") {
        if (!isCodexOauthProvider && !baseUrl.trim()) {
          issues.push(t("providerForm.endpointRequired"));
        }
        if (!isCopilotProvider && !isCodexOauthProvider && !apiKey.trim()) {
          issues.push(t("providerForm.apiKeyRequired"));
        }
      }
      return { leadingIssues, issues };
    },

    requestOverrides: isOfficial
      ? undefined
      : {
          headers: proxySettings.headersOverride,
          body: proxySettings.bodyOverride,
        },

    buildSettingsConfig: (fallback) => fallback,

    buildMeta: () => ({
      commonConfigEnabled: commonConfig.useCommonConfig,
      // 确定 providerType（新建时从预设获取，编辑时从现有数据获取）
      providerType: templatePreset?.providerType || meta?.providerType,
      authBinding: isCopilotProvider
        ? {
            source: "managed_account",
            authProvider: "github_copilot",
            accountId: selectedGitHubAccountId ?? undefined,
          }
        : isCodexOauthProvider
          ? {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: selectedCodexAccountId ?? undefined,
            }
          : undefined,
      // GitHub Copilot 多账号：保存关联的账号 ID
      githubAccountId:
        isCopilotProvider && selectedGitHubAccountId
          ? selectedGitHubAccountId
          : undefined,
      codexFastMode: isCodexOauthProvider ? codexFastMode : undefined,
      customUserAgent: !isOfficial
        ? proxySettings.customUserAgent.trim() || undefined
        : undefined,
      apiFormat: !isOfficial ? apiFormat : undefined,
      apiKeyField:
        !isOfficial && apiKeyField !== "ANTHROPIC_AUTH_TOKEN"
          ? apiKeyField
          : undefined,
      isFullUrl: !isOfficial && proxySettings.isFullUrl ? true : undefined,
    }),

    resetToCustom: () => {},

    applyPreset: (preset) => {
      const config = applyTemplateValues(
        preset.settingsConfig,
        preset.templateValues,
      );
      setApiFormat(preset.apiFormat ?? "anthropic");
      setClaudeMeta(
        "apiKeyField",
        preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN",
      );
      proxySettings.setIsFullUrl(false);
      return presetFormValues(t, preset, config);
    },

    renderFields: (shared) => (
      <ClaudeFormFields
        providerId={providerId}
        shouldShowApiKey={
          (category !== "cloud_provider" ||
            hasApiKeyField(settingsConfig, "claude")) &&
          shouldShowApiKey(settingsConfig, isEditMode)
        }
        apiKey={apiKey}
        onApiKeyChange={handleApiKeyChange}
        category={category}
        shouldShowApiKeyLink={apiKeyLink.shouldShowApiKeyLink}
        websiteUrl={apiKeyLink.websiteUrl}
        isPartner={apiKeyLink.isPartner}
        partnerPromotionKey={apiKeyLink.partnerPromotionKey}
        isCopilotPreset={isCopilotProvider}
        isCodexOauthPreset={isCodexOauthProvider}
        usesOAuth={
          templatePreset?.requiresOAuth === true ||
          isCopilotProvider ||
          isCodexOauthProvider
        }
        isCopilotAuthenticated={isCopilotAuthenticated}
        selectedGitHubAccountId={selectedGitHubAccountId}
        onGitHubAccountSelect={setSelectedGitHubAccountId}
        isCodexOauthAuthenticated={isCodexOauthAuthenticated}
        selectedCodexAccountId={selectedCodexAccountId}
        onCodexAccountSelect={setSelectedCodexAccountId}
        codexFastMode={codexFastMode}
        onCodexFastModeChange={setCodexFastMode}
        templateValueEntries={templateValueEntries}
        templateValues={templateValues}
        templatePresetName={templatePreset?.name || ""}
        onTemplateValueChange={handleTemplateValueChange}
        shouldShowSpeedTest={shared.shouldShowSpeedTest}
        baseUrl={baseUrl}
        onBaseUrlChange={handleClaudeBaseUrlChange}
        isEndpointModalOpen={shared.isEndpointModalOpen}
        onEndpointModalToggle={shared.onEndpointModalToggle}
        onCustomEndpointsChange={
          isEditMode ? undefined : shared.setDraftCustomEndpoints
        }
        autoSelect={shared.autoSelect}
        onAutoSelectChange={shared.onAutoSelectChange}
        showEndpointTools
        shouldShowModelSelector={!isOfficial}
        claudeModel={models.claudeModel}
        defaultHaikuModel={models.defaultHaikuModel}
        defaultHaikuModelName={models.defaultHaikuModelName}
        defaultSonnetModel={models.defaultSonnetModel}
        defaultSonnetModelName={models.defaultSonnetModelName}
        defaultOpusModel={models.defaultOpusModel}
        defaultOpusModelName={models.defaultOpusModelName}
        defaultFableModel={models.defaultFableModel}
        defaultFableModelName={models.defaultFableModelName}
        subagentModel={models.subagentModel}
        onModelChange={models.handleModelChange}
        speedTestEndpoints={speedTestEndpoints}
        apiFormat={apiFormat}
        onApiFormatChange={setApiFormat}
        apiKeyField={apiKeyField}
        onApiKeyFieldChange={handleApiKeyFieldChange}
        isFullUrl={proxySettings.isFullUrl}
        onFullUrlChange={proxySettings.setIsFullUrl}
        customUserAgent={proxySettings.customUserAgent}
        onCustomUserAgentChange={proxySettings.setCustomUserAgent}
        localProxyHeadersOverride={proxySettings.headersOverride}
        onLocalProxyHeadersOverrideChange={proxySettings.setHeadersOverride}
        localProxyBodyOverride={proxySettings.bodyOverride}
        onLocalProxyBodyOverrideChange={proxySettings.setBodyOverride}
      />
    ),

    renderEditor: () => (
      <>
        <CommonConfigEditor
          value={settingsConfig}
          onChange={handleSettingsConfigChange}
          useCommonConfig={commonConfig.useCommonConfig}
          onCommonConfigToggle={commonConfig.handleCommonConfigToggle}
          commonConfigSnippet={commonConfig.commonConfigSnippet}
          onCommonConfigSnippetChange={
            commonConfig.handleCommonConfigSnippetChange
          }
          commonConfigError={commonConfig.commonConfigError}
          onEditClick={() => setIsCommonConfigModalOpen(true)}
          isModalOpen={isCommonConfigModalOpen}
          onModalClose={() => setIsCommonConfigModalOpen(false)}
          onExtract={commonConfig.handleExtract}
          isExtracting={commonConfig.isExtracting}
        />
        <SettingsConfigErrorField />
      </>
    ),
  };
}
