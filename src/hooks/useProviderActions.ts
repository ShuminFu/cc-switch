import { useCallback } from "react";
import { useIsMutating, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import {
  piApi,
  providersApi,
  settingsApi,
  openclawApi,
  type AppId,
} from "@/lib/api";
import type {
  Provider,
  UsageScript,
  OpenClawProviderConfig,
  OpenClawDefaultModel,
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
import { getConfigTomlText } from "@/lib/providerCodecs";
import { extractErrorMessage } from "@/utils/errorUtils";
import { openclawKeys } from "@/hooks/useOpenClaw";
import {
  extractCodexWireApi,
  isCodexAnthropicWireApi,
  isCodexChatWireApi,
} from "@/utils/providerConfigUtils";
import {
  providerNeedsRouting,
  supportsOfficialProxyTakeover,
} from "@/utils/providerCapabilities";
import { isOAuthProviderType } from "@/config/constants";
import { mutationKeys, queryKeys } from "@/lib/query/keys";
import { appHas } from "@/config/apps";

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
  // CCS-070: a switch started by another instance (command palette, deep
  // link) also counts as pending here.
  const pendingSwitches = useIsMutating({
    mutationKey: mutationKeys.switchProvider(activeApp),
  });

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
          t("notifications.syncClaudePluginFailed", {
            defaultValue: "Sync Claude plugin failed",
          });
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
        ensureGrokBuildOfficialSeed?: boolean;
      },
    ) => {
      const enhanced = injectCodingPlanUsageScript(activeApp, provider);
      const created = await addProviderMutation.mutateAsync(enhanced);

      // OpenClaw: register models to allowlist after adding provider
      if (activeApp === "openclaw" && provider.suggestedDefaults) {
        const suggested = provider.suggestedDefaults;
        const register = async (): Promise<void> => {
          try {
            const { model, modelCatalog } = suggested;
            let modelsRegistered = false;

            // 1. Merge model catalog (allowlist)
            if (modelCatalog && Object.keys(modelCatalog).length > 0) {
              const existingCatalog =
                (await openclawApi.getModelCatalog()) || {};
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

            if (modelsRegistered) {
              toast.success(
                t("notifications.openclawModelsRegistered", {
                  defaultValue: "Models have been registered to /model list",
                }),
                { closeButton: true },
              );
            }
          } catch (error) {
            // The provider itself is saved; tell the user the models are
            // missing from OpenClaw's /model list and offer a retry instead
            // of only logging (FE-PROV-50).
            console.warn(
              "[OpenClaw] Failed to register models to allowlist:",
              error,
            );
            toast.warning(
              t("notifications.openclawModelsRegisterFailed", {
                defaultValue:
                  "Provider added, but its models could not be registered in OpenClaw: {{error}}",
                error: extractErrorMessage(error),
              }),
              {
                closeButton: true,
                action: {
                  label: t("common.retry", { defaultValue: "Retry" }),
                  onClick: () => void register(),
                },
              },
            );
          }
        };
        await register();
      }
      return created;
    },
    [addProviderMutation, activeApp, queryClient, t],
  );

  // 更新供应商
  const updateProvider = useCallback(
    async (provider: Provider, originalId?: string) => {
      await updateProviderMutation.mutateAsync({
        provider,
        originalId,
      });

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

  // Codex official account cards can reuse the active native ChatGPT login
  // through local routing. Other apps' official providers remain blocked.
  // Returns true (and tells the user) when the switch must not happen.
  const blockedByTakeover = useCallback(
    (provider: Provider) => {
      if (
        isProxyTakeover &&
        provider.category === "official" &&
        !supportsOfficialProxyTakeover(activeApp, provider)
      ) {
        toast.error(
          t("notifications.officialBlockedByProxy", {
            defaultValue:
              "Cannot switch to official provider while local routing is active. Using routing with official APIs may cause account bans.",
          }),
          { duration: 6000 },
        );
        return true;
      }
      return false;
    },
    [activeApp, isProxyTakeover, t],
  );

  // 切换供应商
  const switchProvider = useCallback(
    async (provider: Provider) => {
      const isCopilotProvider =
        activeApp === "claude" &&
        provider.meta?.providerType === "github_copilot";
      const isCodexLike = activeApp === "codex" || activeApp === "grokbuild";
      const configToml = getConfigTomlText(provider.settingsConfig);
      const wireApi =
        configToml !== undefined ? extractCodexWireApi(configToml) : undefined;
      const isCodexChatFormat =
        isCodexLike &&
        (provider.meta?.apiFormat === "openai_chat" ||
          isCodexChatWireApi(wireApi));
      const isCodexAnthropicFormat =
        isCodexLike &&
        (provider.meta?.apiFormat === "anthropic" ||
          isCodexAnthropicWireApi(wireApi));

      // Claude Desktop 的路由开关就是代理进程本身；其余应用还必须开启当前
      // 应用的 takeover。不能只看全局进程，否则其它应用已接管时会漏判；也
      // 不能只看 takeover，否则 Desktop 在路由已运行时会持续误报。
      const routingReady =
        activeApp === "claude-desktop"
          ? isProxyRunning === true
          : isProxyTakeover === true;

      // Determine why this provider requires the proxy.
      let proxyRequiredReason: string | null = null;
      if (!routingReady && providerNeedsRouting(activeApp, provider)) {
        if (isCopilotProvider) {
          proxyRequiredReason = t("notifications.proxyReasonCopilot", {
            defaultValue: "uses GitHub Copilot as a Claude provider",
          });
        } else if (isOAuthProviderType(provider.meta?.providerType)) {
          // 托管 OAuth（codex_oauth / xai_oauth 等）：凭据由本地代理注入，
          // 是否需路由由 providerType 权威决定，不看 apiFormat（后端亦无视，
          // 见 forwarder.rs）——避免 codex_oauth 被改成 anthropic / 旧数据缺省
          // apiFormat 时漏判。Claude 下的 Copilot 保留上面的专属文案。
          proxyRequiredReason = t("notifications.proxyReasonManagedOAuth", {
            defaultValue: "使用托管 OAuth 登录（令牌由本地路由注入）",
          });
        } else if (
          provider.meta?.apiFormat === "openai_chat" &&
          activeApp === "claude"
        ) {
          proxyRequiredReason = t("notifications.proxyReasonOpenAIChat", {
            defaultValue: "uses OpenAI Chat API format",
          });
        } else if (
          provider.meta?.apiFormat === "openai_responses" &&
          activeApp === "claude"
        ) {
          proxyRequiredReason = t("notifications.proxyReasonOpenAIResponses", {
            defaultValue: "uses OpenAI Responses API format",
          });
        } else if (isCodexChatFormat) {
          proxyRequiredReason = t("notifications.proxyReasonOpenAIChat", {
            defaultValue: "uses OpenAI Chat API format",
          });
        } else if (isCodexAnthropicFormat) {
          proxyRequiredReason = t(
            "notifications.proxyReasonAnthropicMessages",
            {
              defaultValue: "uses Anthropic Messages API format",
            },
          );
        } else if (
          activeApp === "claude-desktop" &&
          provider.meta?.claudeDesktopMode === "proxy"
        ) {
          proxyRequiredReason = t("notifications.proxyReasonClaudeDesktop", {
            defaultValue: "uses Claude Desktop local routing mode",
          });
        } else if (
          provider.meta?.isFullUrl &&
          (activeApp === "claude" ||
            activeApp === "codex" ||
            activeApp === "grokbuild")
        ) {
          proxyRequiredReason = t("notifications.proxyReasonFullUrl", {
            defaultValue: "has full URL connection mode enabled",
          });
        } else {
          proxyRequiredReason = t("notifications.proxyReasonRoutingRequired", {
            defaultValue: "需要本地路由处理请求",
          });
        }
      }

      if (proxyRequiredReason) {
        toast.warning(
          t("notifications.proxyRequiredForSwitch", {
            reason: proxyRequiredReason,
            defaultValue:
              "This provider {{reason}}, requires the routing service to work properly. Start routing first.",
          }),
        );
      }

      if (blockedByTakeover(provider)) return;

      // Remember who was current so the success toast can offer Undo
      // (FE-ARCH-17). Additive apps add to the live config instead.
      const cachedProviders = appHas(activeApp, "additiveLiveConfig")
        ? undefined
        : queryClient.getQueryData<{
            providers?: Record<string, Provider>;
            currentProviderId?: string;
          }>(queryKeys.providers.byApp(activeApp));
      const previousId = cachedProviders?.currentProviderId;
      const previousProvider = previousId
        ? cachedProviders?.providers?.[previousId]
        : undefined;
      const undoAction =
        previousId && previousId !== provider.id
          ? {
              label: t("common.undo", { defaultValue: "Undo" }),
              onClick: () => {
                // CCS-070: Undo is a switch and goes through the same guard.
                if (previousProvider && blockedByTakeover(previousProvider)) {
                  return;
                }
                void switchProviderMutation
                  .mutateAsync(previousId)
                  .then(async () => {
                    // Undo is a switch: run the same post-switch side
                    // effects (Claude plugin config) as a normal switch.
                    if (previousProvider) {
                      await syncClaudePlugin(previousProvider);
                    }
                    toast.success(
                      t("notifications.switchUndone", {
                        defaultValue: "Switched back",
                      }),
                      { closeButton: true },
                    );
                  })
                  .catch(() => {
                    // The mutation's onError already reported it.
                  });
              },
            }
          : undefined;

      try {
        const result = await switchProviderMutation.mutateAsync(provider.id);
        await syncClaudePlugin(provider);

        // Switch warnings are folded into the success toast so one switch
        // shows one toast (FE-ARCH-36). They are surfaced by code: a generic
        // "backfill failed" message for an auth-cleanup warning would point
        // the user at the wrong problem entirely.
        const warnings = result?.warnings ?? [];
        const authCleanupFailed = warnings.some((warning) =>
          warning.startsWith("codex_auth_cleanup_failed"),
        );
        const hasOtherWarnings = warnings.some(
          (warning) => !warning.startsWith("codex_auth_cleanup_failed"),
        );
        const warningMessages: string[] = [];
        if (authCleanupFailed) {
          warningMessages.push(
            t("notifications.codexAuthCleanupFailed", {
              defaultValue:
                "Switched successfully, but auth.json could not be removed — the official login credentials are still on disk; delete auth.json from the Codex config directory to remove them",
            }),
          );
        }
        if (hasOtherWarnings) {
          warningMessages.push(
            t("notifications.backfillWarning", {
              defaultValue:
                "Switched successfully, but failed to save changes back to the previous provider",
            }),
          );
        }
        const backfillWarning = warningMessages.length
          ? warningMessages.join(" ")
          : undefined;
        const warningDuration = authCleanupFailed ? 6000 : 5000;
        if (backfillWarning && proxyRequiredReason) {
          toast.warning(backfillWarning, { duration: warningDuration });
        }

        // 若已弹过 proxyRequired 警告则不再弹 success
        if (!proxyRequiredReason) {
          let messageKey = "notifications.switchSuccess";
          let defaultMessage = "切换成功！";
          if (activeApp === "codex") {
            messageKey = "notifications.codexRestartRequired";
            defaultMessage = "切换成功，请重启客户端以生效";
          } else if (activeApp === "grokbuild") {
            messageKey = "notifications.grokBuildRestartRequired";
            defaultMessage = "切换成功，请重启 Grok Build 以生效";
          } else if (activeApp === "claude-desktop") {
            if (provider.meta?.claudeDesktopMode === "proxy") {
              messageKey = "notifications.claudeDesktopProxyRestartRequired";
              defaultMessage =
                "切换成功，请保持 CC Switch 运行，并重启 Claude Desktop 后生效";
            } else {
              messageKey = "notifications.claudeDesktopRestartRequired";
              defaultMessage = "切换成功，重启 Claude Desktop 后生效";
            }
          } else if (activeApp === "opencode" || activeApp === "openclaw") {
            messageKey = "notifications.addToConfigSuccess";
            defaultMessage = "已添加到配置";
          }
          if (backfillWarning) {
            toast.warning(t(messageKey, { defaultValue: defaultMessage }), {
              description: backfillWarning,
              duration: warningDuration,
              closeButton: true,
            });
          } else {
            toast.success(t(messageKey, { defaultValue: defaultMessage }), {
              closeButton: true,
              ...(undoAction ? { action: undoAction, duration: 8000 } : {}),
            });
          }
        }
      } catch {
        // 错误提示由 mutation 处理
      }
    },
    [
      switchProviderMutation,
      syncClaudePlugin,
      blockedByTakeover,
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

        if (activeApp === "pi") {
          await piApi.updateProviderUsageScript(provider.id, script);
        } else {
          await providersApi.update(updatedProvider, activeApp);
        }
        await queryClient.invalidateQueries({
          queryKey: queryKeys.providers.byApp(activeApp),
        });
        // 🔧 保存用量脚本后，也应该失效该 provider 的用量查询缓存
        // 这样主页列表会使用新配置重新查询，而不是使用测试时的缓存
        await queryClient.invalidateQueries({
          queryKey: usageKeys.script(provider.id, activeApp),
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.subscription.quota(activeApp),
        });
        toast.success(
          t("provider.usageSaved", {
            defaultValue: "Usage query configuration saved",
          }),
          { closeButton: true },
        );
      } catch (error) {
        const detail =
          extractErrorMessage(error) ||
          t("provider.usageSaveFailed", {
            defaultValue: "Failed to save usage query configuration",
          });
        toast.error(detail);
      }
    },
    [activeApp, queryClient, t],
  );

  // Set provider as default model (OpenClaw only)
  const setAsDefaultModel = useCallback(
    async (provider: Provider, modelId?: string) => {
      const config = provider.settingsConfig as OpenClawProviderConfig;
      if (!config.models || config.models.length === 0) {
        toast.error(
          t("notifications.openclawNoModels", {
            defaultValue: "No models configured",
          }),
        );
        return;
      }

      const selectedModel = modelId
        ? config.models.find((model) => model.id === modelId)
        : config.models[0];
      if (!selectedModel) {
        toast.error(
          t("notifications.openclawModelNotFound", {
            defaultValue: "所选模型已不存在，请刷新后重试",
          }),
        );
        return;
      }

      try {
        const primary = `${provider.id}/${selectedModel.id}`;
        const existingDefault = await openclawApi.getDefaultModel();
        const model: OpenClawDefaultModel = {
          ...(existingDefault ?? {}),
          primary,
        };
        if (existingDefault?.fallbacks) {
          model.fallbacks = existingDefault.fallbacks.filter(
            (fallback) => fallback !== primary,
          );
        }

        await openclawApi.setDefaultModel(model);
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.defaultModel,
        });
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.health,
        });
        toast.success(
          t("notifications.openclawDefaultModelSet", {
            defaultValue: "Set as default model",
          }),
          { closeButton: true },
        );
      } catch (error) {
        const detail =
          extractErrorMessage(error) ||
          t("notifications.openclawDefaultModelSetFailed", {
            defaultValue: "Failed to set default model",
          });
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
      switchProviderMutation.isPending ||
      pendingSwitches > 0,
  };
}
