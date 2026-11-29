import { useCallback, useState } from "react";
import type { UseFormReturn } from "react-hook-form";
import type { AppId } from "@/lib/api";
import type {
  ClaudeApiFormat,
  ClaudeApiKeyField,
  ProviderCategory,
} from "@/types";
import type { ProviderFormData } from "@/lib/schemas/provider";
import { resolveManagedAccountId } from "@/lib/authBinding";
import {
  useBaseUrlState,
  useModelState,
  useCopilotAuth,
  useCodexOauth,
} from "../hooks";
import type { ProviderFormInitialData } from "./types";

export interface UseClaudeFormSectionParams {
  appId: AppId;
  initialData: ProviderFormInitialData;
  category: ProviderCategory | undefined;
  form: UseFormReturn<ProviderFormData>;
  handleSettingsConfigChange: (config: string) => void;
}

/**
 * Claude Code form state: base URL and model fields mirrored into settingsConfig, upstream API format, API key env field, and GitHub Copilot / ChatGPT (Codex OAuth) account selection (CCS-213: owned by ClaudeSection).
 */
export function useClaudeFormSection({
  appId,
  initialData,
  category,
  form,
  handleSettingsConfigChange,
}: UseClaudeFormSectionParams) {
  const [localApiKeyField, setLocalApiKeyField] = useState<ClaudeApiKeyField>(
    () => {
      if (appId !== "claude") return "ANTHROPIC_AUTH_TOKEN";
      if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
      // Infer from existing config env
      const env = initialData?.settingsConfig?.env as
        | Record<string, unknown>
        | undefined;
      if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
      return "ANTHROPIC_AUTH_TOKEN";
    },
  );

  const { baseUrl, handleClaudeBaseUrlChange } = useBaseUrlState({
    appType: appId,
    category,
    settingsConfig: form.getValues("settingsConfig"),
    codexConfig: "",
    onSettingsConfigChange: handleSettingsConfigChange,
    onCodexConfigChange: () => {},
  });

  const {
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
    handleModelChange,
  } = useModelState({
    settingsConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
  });

  const [localApiFormat, setLocalApiFormat] = useState<ClaudeApiFormat>(() => {
    if (appId !== "claude") return "anthropic";
    return initialData?.meta?.apiFormat ?? "anthropic";
  });

  const handleApiFormatChange = useCallback((format: ClaudeApiFormat) => {
    setLocalApiFormat(format);
  }, []);

  const handleApiKeyFieldChange = useCallback(
    (field: ClaudeApiKeyField) => {
      const prev = localApiKeyField;
      setLocalApiKeyField(field);

      // Swap the env key name in settingsConfig
      try {
        const raw = form.getValues("settingsConfig");
        const config = JSON.parse(raw || "{}");
        if (config?.env && prev in config.env) {
          const value = config.env[prev];
          delete config.env[prev];
          config.env[field] = value;
          const updated = JSON.stringify(config, null, 2);
          form.setValue("settingsConfig", updated);
          handleSettingsConfigChange(updated);
        }
      } catch {
        // ignore parse errors during editing
      }
    },
    [localApiKeyField, form, handleSettingsConfigChange],
  );

  // Copilot OAuth 认证状态（仅 Claude 应用需要）
  const { isAuthenticated: isCopilotAuthenticated } = useCopilotAuth();

  // Codex OAuth 认证状态（ChatGPT Plus/Pro 反代）
  const { isAuthenticated: isCodexOauthAuthenticated } = useCodexOauth();

  // 选中的 GitHub 账号 ID（多账号支持）
  const [selectedGitHubAccountId, setSelectedGitHubAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "github_copilot"));

  // 选中的 ChatGPT 账号 ID（Codex OAuth 多账号支持）
  const [selectedCodexAccountId, setSelectedCodexAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "codex_oauth"));
  const [codexFastMode, setCodexFastMode] = useState<boolean>(
    () => initialData?.meta?.codexFastMode ?? false,
  );

  return {
    localApiKeyField,
    setLocalApiKeyField,
    baseUrl,
    handleClaudeBaseUrlChange,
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
    handleModelChange,
    localApiFormat,
    setLocalApiFormat,
    handleApiFormatChange,
    handleApiKeyFieldChange,
    isCopilotAuthenticated,
    isCodexOauthAuthenticated,
    selectedGitHubAccountId,
    setSelectedGitHubAccountId,
    selectedCodexAccountId,
    setSelectedCodexAccountId,
    codexFastMode,
    setCodexFastMode,
  };
}
