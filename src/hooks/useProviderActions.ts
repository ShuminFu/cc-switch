import { useCallback } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { providersApi, settingsApi, openclawApi, type AppId } from "@/lib/api";
import type {
  Provider,
  UsageScript,
  OpenClawProviderConfig,
  OpenClawDefaultModel,
  Settings,
} from "@/types";
import type { OpenClawSuggestedDefaults } from "@/config/openclawProviderPresets";
import { injectCodingPlanUsageScript } from "@/config/codingPlanProviders";
import {
  useAddProviderMutation,
  useUpdateProviderMutation,
  useDeleteProviderMutation,
  useSwitchProviderMutation,
} from "@/lib/query";
import { usageKeys } from "@/lib/query/usage";
import { extractErrorMessage } from "@/utils/errorUtils";
import { openclawKeys } from "@/hooks/useOpenClaw";
import {
  extractCodexWireApi,
  isCodexAnthropicWireApi,
  isCodexChatWireApi,
} from "@/utils/providerConfigUtils";
import { supportsOfficialProxyTakeover } from "@/utils/providerCapabilities";
import { queryKeys } from "@/lib/query/keys";
import { parseManagedOverrideWarning } from "@/lib/api/managedSettings";
import { getString } from "@/utils/objectPath";
import { confirmSwitch } from "@/lib/switchPreviewGate";
import { UNDO_TOAST_MS, undoSwitch } from "@/lib/undoSwitch";

/**
 * Hook for managing provider actions (add, update, delete, switch)
 * Extracts business logic from App.tsx
 */
export function useProviderActions(
  activeApp: AppId,
  isProxyRunning?: boolean,
  isProxyTakeover?: boolean,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const addProviderMutation = useAddProviderMutation(activeApp);
  const updateProviderMutation = useUpdateProviderMutation(activeApp);
  const deleteProviderMutation = useDeleteProviderMutation(activeApp);
  const switchProviderMutation = useSwitchProviderMutation(activeApp);

  // Claude 插件同步逻辑
  const syncClaudePlugin = useCallback(
    async (provider: Provider) => {
      if (activeApp !== "claude") return;

      try {
        const settings = await settingsApi.get();
        if (!settings?.enableClaudePluginIntegration) {
          return;
        }

        const isOfficial = provider.category === "official";
        await settingsApi.applyClaudePluginConfig({ official: isOfficial });

        // 静默执行，不显示成功通知
      } catch (error) {
        const detail =
          extractErrorMessage(error) ||
          t("notifications.syncClaudePluginFailed");
        toast.error(detail, { duration: 4200 });
      }
    },
    [activeApp, t],
  );

  // 添加供应商
  const addProvider = useCallback(
    async (
      provider: Omit<Provider, "id"> & {
        providerKey?: string;
        suggestedDefaults?: OpenClawSuggestedDefaults;
        addToLive?: boolean;
        ensureClaudeDesktopOfficialSeed?: boolean;
        ensureCodexOfficialSeed?: boolean;
      },
    ) => {
      const enhanced = injectCodingPlanUsageScript(activeApp, provider);
      await addProviderMutation.mutateAsync(enhanced);

      // OpenClaw: register models to allowlist after adding provider
      if (activeApp === "openclaw" && provider.suggestedDefaults) {
        const { model, modelCatalog } = provider.suggestedDefaults;
        let modelsRegistered = false;

        try {
          // 1. Merge model catalog (allowlist)
          if (modelCatalog && Object.keys(modelCatalog).length > 0) {
            const existingCatalog = (await openclawApi.getModelCatalog()) || {};
            const mergedCatalog = { ...existingCatalog, ...modelCatalog };
            await openclawApi.setModelCatalog(mergedCatalog);
            await queryClient.invalidateQueries({
              queryKey: openclawKeys.health,
            });
            modelsRegistered = true;
          }

          // 2. Set default model (only if not already set)
          if (model) {
            const existingDefault = await openclawApi.getDefaultModel();
            if (!existingDefault?.primary) {
              await openclawApi.setDefaultModel(model);
              await queryClient.invalidateQueries({
                queryKey: openclawKeys.health,
              });
            }
          }

          // Show success toast if models were registered
          if (modelsRegistered) {
            toast.success(t("notifications.openclawModelsRegistered"), {
              closeButton: true,
            });
          }
        } catch (error) {
          // Log warning but don't block main flow - provider config is already saved
          console.warn(
            "[OpenClaw] Failed to register models to allowlist:",
            error,
          );
        }
      }
    },
    [addProviderMutation, activeApp, queryClient, t],
  );

  // 更新供应商
  const updateProvider = useCallback(
    async (provider: Provider, originalId?: string) => {
      await updateProviderMutation.mutateAsync({ provider, originalId });

      // 更新托盘菜单（失败不影响主操作）
      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        console.error(
          "Failed to update tray menu after updating provider",
          trayError,
        );
      }
    },
    [updateProviderMutation],
  );

  // 切换供应商
  const switchProvider = useCallback(
    async (provider: Provider) => {
      const isCopilotProvider =
        activeApp === "claude" &&
        provider.meta?.providerType === "github_copilot";
      const codexConfigText = getString(provider.settingsConfig, "config");
      const isCodexChatFormat =
        (activeApp === "codex" || activeApp === "grokbuild") &&
        (provider.meta?.apiFormat === "openai_chat" ||
          (codexConfigText !== undefined &&
            isCodexChatWireApi(extractCodexWireApi(codexConfigText))));
      const isCodexAnthropicFormat =
        (activeApp === "codex" || activeApp === "grokbuild") &&
        (provider.meta?.apiFormat === "anthropic" ||
          (codexConfigText !== undefined &&
            isCodexAnthropicWireApi(extractCodexWireApi(codexConfigText))));

      // Determine why this provider requires the proxy
      let proxyRequiredReason: string | null = null;
      if (!isProxyRunning && provider.category !== "official") {
        if (isCopilotProvider) {
          proxyRequiredReason = t("notifications.proxyReasonCopilot");
        } else if (
          provider.meta?.apiFormat === "openai_chat" &&
          activeApp === "claude"
        ) {
          proxyRequiredReason = t("notifications.proxyReasonOpenAIChat");
        } else if (
          provider.meta?.apiFormat === "openai_responses" &&
          activeApp === "claude"
        ) {
          proxyRequiredReason = t("notifications.proxyReasonOpenAIResponses");
        } else if (isCodexChatFormat) {
          proxyRequiredReason = t("notifications.proxyReasonOpenAIChat");
        } else if (isCodexAnthropicFormat) {
          proxyRequiredReason = t("notifications.proxyReasonAnthropicMessages");
        } else if (
          activeApp === "claude-desktop" &&
          provider.meta?.claudeDesktopMode === "proxy"
        ) {
          proxyRequiredReason = t("notifications.proxyReasonClaudeDesktop");
        } else if (
          provider.meta?.isFullUrl &&
          (activeApp === "claude" ||
            activeApp === "codex" ||
            activeApp === "grokbuild")
        ) {
          proxyRequiredReason = t("notifications.proxyReasonFullUrl");
        }
      }

      if (proxyRequiredReason) {
        toast.warning(
          t("notifications.proxyRequiredForSwitch", {
            reason: proxyRequiredReason,
          }),
        );
      }

      // The built-in Codex official provider can reuse Codex's native ChatGPT
      // login through local routing. Other official providers remain blocked.
      const officialSupportsTakeover = supportsOfficialProxyTakeover(
        activeApp,
        provider,
      );
      if (
        isProxyTakeover &&
        provider.category === "official" &&
        !officialSupportsTakeover
      ) {
        toast.error(t("notifications.officialBlockedByProxy"), {
          duration: 6000,
        });
        return;
      }

      // CCS-716: optionally preview the files the switch writes first.
      const previewMode = queryClient.getQueryData<Settings>(
        queryKeys.settings,
      )?.switchPreviewMode;
      const proceed = await confirmSwitch(
        previewMode,
        activeApp,
        provider.id,
        provider.name,
      );
      if (!proceed) return;

      try {
        const result = await switchProviderMutation.mutateAsync(provider.id);
        await syncClaudePlugin(provider);

        // Show backfill warning if present
        if (result?.warnings?.length) {
          const isMergeFailure = (w: string) =>
            w.startsWith("common_config_merge_failed:");
          // CCS-719: an organisation-managed settings file overrides keys.
          const managed = result.warnings
            .map(parseManagedOverrideWarning)
            .filter((m) => m !== null);
          if (managed.length > 0) {
            toast.warning(t("managedSettings.switchOverridden"), {
              description: managed
                .map((m) => `${m.path}: ${m.keys.join(", ")}`)
                .join("\n"),
              duration: 10000,
            });
          }
          // The provider was written without the shared common config
          // (CCS-519): say so instead of silently dropping hooks/permissions.
          if (result.warnings.some(isMergeFailure)) {
            toast.warning(t("notifications.commonConfigMergeFailed"), {
              duration: 8000,
            });
          }
          if (
            result.warnings.some(
              (w) => !isMergeFailure(w) && !parseManagedOverrideWarning(w),
            )
          ) {
            toast.warning(t("notifications.backfillWarning"), {
              duration: 5000,
            });
          }
        }

        // 若已弹过 proxyRequired 警告则不再弹 success
        if (!proxyRequiredReason) {
          let messageKey = "notifications.switchSuccess";
          if (activeApp === "codex") {
            messageKey = "notifications.codexRestartRequired";
          } else if (activeApp === "grokbuild") {
            messageKey = "notifications.grokBuildRestartRequired";
          } else if (activeApp === "claude-desktop") {
            if (provider.meta?.claudeDesktopMode === "proxy") {
              messageKey = "notifications.claudeDesktopProxyRestartRequired";
            } else {
              messageKey = "notifications.claudeDesktopRestartRequired";
            }
          } else if (activeApp === "opencode" || activeApp === "openclaw") {
            messageKey = "notifications.addToConfigSuccess";
          }
          // CCS-1305: undo the switch right from the toast.
          const entryId = result?.historyEntryId;
          toast.success(t(messageKey), {
            closeButton: true,
            duration: UNDO_TOAST_MS,
            action: {
              label: t("notifications.undo"),
              onClick: () => {
                undoSwitch(queryClient, { entryId, app: activeApp })
                  .then((reverted) => {
                    if (reverted)
                      toast.success(t("notifications.switchUndone"));
                  })
                  .catch((error) =>
                    toast.error(
                      t("notifications.undoFailed", {
                        error: extractErrorMessage(error),
                      }),
                    ),
                  );
              },
            },
          });
        }
      } catch {
        // 错误提示由 mutation 处理
      }
    },
    [
      switchProviderMutation,
      syncClaudePlugin,
      activeApp,
      isProxyRunning,
      isProxyTakeover,
      queryClient,
      t,
    ],
  );

  // 删除供应商
  const deleteProvider = useCallback(
    async (id: string) => {
      await deleteProviderMutation.mutateAsync(id);
    },
    [deleteProviderMutation],
  );

  // 保存用量脚本
  const saveUsageScript = useCallback(
    async (provider: Provider, script: UsageScript) => {
      try {
        const updatedProvider: Provider = {
          ...provider,
          meta: {
            ...provider.meta,
            usage_script: script,
          },
        };

        await providersApi.update(updatedProvider, activeApp);
        await queryClient.invalidateQueries({
          queryKey: queryKeys.providers.list(activeApp),
        });
        // 🔧 保存用量脚本后，也应该失效该 provider 的用量查询缓存
        // 这样主页列表会使用新配置重新查询，而不是使用测试时的缓存
        await queryClient.invalidateQueries({
          queryKey: usageKeys.script(provider.id, activeApp),
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.subscription.quota(activeApp),
        });
        toast.success(t("provider.usageSaved"), { closeButton: true });
      } catch (error) {
        const detail =
          extractErrorMessage(error) || t("provider.usageSaveFailed");
        toast.error(detail);
      }
    },
    [activeApp, queryClient, t],
  );

  // Set provider as default model (OpenClaw only)
  const setAsDefaultModel = useCallback(
    async (provider: Provider) => {
      const config = provider.settingsConfig as OpenClawProviderConfig;
      if (!config.models || config.models.length === 0) {
        toast.error(t("notifications.openclawNoModels"));
        return;
      }

      const model: OpenClawDefaultModel = {
        primary: `${provider.id}/${config.models[0].id}`,
        fallbacks: config.models.slice(1).map((m) => `${provider.id}/${m.id}`),
      };

      try {
        await openclawApi.setDefaultModel(model);
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.defaultModel,
        });
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.health,
        });
        toast.success(t("notifications.openclawDefaultModelSet"), {
          closeButton: true,
        });
      } catch (error) {
        const detail =
          extractErrorMessage(error) ||
          t("notifications.openclawDefaultModelSetFailed");
        toast.error(detail);
      }
    },
    [queryClient, t],
  );

  return {
    addProvider,
    updateProvider,
    switchProvider,
    deleteProvider,
    saveUsageScript,
    setAsDefaultModel,
    isLoading:
      addProviderMutation.isPending ||
      updateProviderMutation.isPending ||
      deleteProviderMutation.isPending ||
      switchProviderMutation.isPending,
  };
}
