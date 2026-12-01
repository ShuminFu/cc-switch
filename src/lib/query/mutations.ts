import { notifyError } from "@/lib/errors/notify";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { providersApi, sessionsApi, settingsApi, type AppId } from "@/lib/api";
import type {
  DeleteSessionOptions,
  SessionAnnotation,
} from "@/lib/api/sessions";
import type { SwitchResult } from "@/lib/api/providers";
import type { Provider, SessionMeta, Settings } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { generateUUID } from "@/utils/uuid";
import { openclawKeys } from "@/hooks/useOpenClaw";
import { invalidateHermesProviderCaches } from "@/hooks/useHermes";
import { usageKeys } from "@/lib/query/usage";
import { CODEX_OFFICIAL_PROVIDER_ID } from "@/utils/providerCapabilities";
import { queryKeys } from "@/lib/query/keys";

export const useAddProviderMutation = (appId: AppId) => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    mutationFn: async (
      providerInput: Omit<Provider, "id"> & {
        providerKey?: string;
        addToLive?: boolean;
        ensureClaudeDesktopOfficialSeed?: boolean;
        ensureCodexOfficialSeed?: boolean;
      },
    ) => {
      const {
        providerKey: _providerKey,
        addToLive,
        ensureClaudeDesktopOfficialSeed,
        ensureCodexOfficialSeed,
        ...rest
      } = providerInput;

      if (appId === "claude-desktop" && ensureClaudeDesktopOfficialSeed) {
        await providersApi.ensureClaudeDesktopOfficialProvider();
        const providers = await providersApi.getAll(appId);
        const officialProvider = providers["claude-desktop-official"];
        if (!officialProvider) {
          throw new Error("Claude Desktop official provider was not created");
        }
        return officialProvider;
      }

      if (appId === "codex" && ensureCodexOfficialSeed) {
        await providersApi.ensureCodexOfficialProvider();
        const providers = await providersApi.getAll(appId);
        const officialProvider = providers[CODEX_OFFICIAL_PROVIDER_ID];
        if (!officialProvider) {
          throw new Error("Codex official provider was not created");
        }
        return officialProvider;
      }

      let id: string;

      if (appId === "opencode" || appId === "openclaw" || appId === "hermes") {
        if (
          providerInput.category === "omo" ||
          providerInput.category === "omo-slim"
        ) {
          const prefix = providerInput.category === "omo" ? "omo" : "omo-slim";
          id = `${prefix}-${generateUUID()}`;
        } else {
          if (!providerInput.providerKey) {
            throw new Error(`Provider key is required for ${appId}`);
          }
          id = providerInput.providerKey;
        }
      } else {
        id = generateUUID();
      }

      const newProvider: Provider = {
        ...rest,
        id,
        createdAt: Date.now(),
      };

      await providersApi.add(newProvider, appId, addToLive);
      return newProvider;
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers(appId),
      });

      if (appId === "opencode") {
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoCurrentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoProviderCount,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlimCurrentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlimProviderCount,
        });
      }

      if (appId === "openclaw") {
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.health,
        });
      }

      if (appId === "hermes") {
        await invalidateHermesProviderCaches(queryClient);
      }

      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        console.error(
          "Failed to update tray menu after adding provider",
          trayError,
        );
      }

      toast.success(
        t("notifications.providerAdded", {
          defaultValue: "供应商已添加",
        }),
        {
          closeButton: true,
        },
      );
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("notifications.addFailed", {
          defaultValue: "添加供应商失败: {{error}}",
          error: detail,
        }),
      );
    },
  });
};

export const useUpdateProviderMutation = (appId: AppId) => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    mutationFn: async ({
      provider,
      originalId,
    }: {
      provider: Provider;
      originalId?: string;
    }) => {
      await providersApi.update(provider, appId, originalId);
      return provider;
    },
    onSuccess: async (provider, variables) => {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers(appId),
      });
      await queryClient.invalidateQueries({
        queryKey: usageKeys.script(provider.id, appId),
      });
      if (variables.originalId && variables.originalId !== provider.id) {
        await queryClient.invalidateQueries({
          queryKey: usageKeys.script(variables.originalId, appId),
        });
      }
      if (appId === "openclaw") {
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.health,
        });
      }
      if (appId === "hermes") {
        await invalidateHermesProviderCaches(queryClient);
      }
      toast.success(
        t("notifications.updateSuccess", {
          defaultValue: "供应商更新成功",
        }),
        {
          closeButton: true,
        },
      );
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("notifications.updateFailed", {
          defaultValue: "更新供应商失败: {{error}}",
          error: detail,
        }),
      );
    },
  });
};

export const useDeleteProviderMutation = (appId: AppId) => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    // 删除前从缓存取出完整实体，供"撤销"按原样恢复（UX-12）
    onMutate: (providerId: string) => {
      const cached = queryClient.getQueryData<{
        providers: Record<string, Provider>;
      }>(["providers", appId]);
      return { deleted: cached?.providers?.[providerId] };
    },
    mutationFn: async (providerId: string) => {
      await providersApi.delete(providerId, appId);
    },
    onSuccess: async (_data, _providerId, context) => {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers(appId),
      });

      if (appId === "opencode") {
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoCurrentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoProviderCount,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlimCurrentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlimProviderCount,
        });
      }

      if (appId === "openclaw") {
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.health,
        });
      }

      if (appId === "hermes") {
        await invalidateHermesProviderCaches(queryClient);
      }

      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        console.error(
          "Failed to update tray menu after deleting provider",
          trayError,
        );
      }

      const deleted = context?.deleted;
      toast.success(
        t("notifications.deleteSuccess", {
          defaultValue: "供应商已删除",
        }),
        {
          closeButton: true,
          duration: deleted ? 8000 : undefined,
          action: deleted
            ? {
                label: t("common.undo", { defaultValue: "撤销" }),
                onClick: () => {
                  void (async () => {
                    try {
                      // 原样恢复：id、名称、排序与 settingsConfig 均保持不变
                      await providersApi.add(deleted, appId, false);
                      await queryClient.invalidateQueries({
                        queryKey: queryKeys.providers(appId),
                      });
                      await providersApi.updateTrayMenu().catch(() => {});
                    } catch (error) {
                      notifyError(
                        t("notifications.undoFailed", {
                          defaultValue: "撤销失败",
                        }),
                        error,
                      );
                    }
                  })();
                },
              }
            : undefined,
        },
      );
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("notifications.deleteFailed", {
          defaultValue: "删除供应商失败: {{error}}",
          error: detail,
        }),
      );
    },
  });
};

export const useSwitchProviderMutation = (appId: AppId) => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    mutationFn: async (providerId: string): Promise<SwitchResult> => {
      return await providersApi.switch(providerId, appId);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers(appId),
      });
      if (appId === "claude-desktop") {
        await queryClient.invalidateQueries({
          queryKey: queryKeys.proxyStatus,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.claudeDesktopStatus,
        });
      }

      // OpenCode/OpenClaw: also invalidate live provider IDs cache to update button state
      if (appId === "opencode") {
        await queryClient.invalidateQueries({
          queryKey: queryKeys.opencodeLiveProviderIds,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoCurrentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlimCurrentProviderId,
        });
      }
      if (appId === "openclaw") {
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.liveProviderIds,
        });
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.defaultModel,
        });
        await queryClient.invalidateQueries({
          queryKey: openclawKeys.health,
        });
      }
      if (appId === "hermes") {
        await invalidateHermesProviderCaches(queryClient);
      }

      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        console.error(
          "Failed to update tray menu after switching provider",
          trayError,
        );
      }
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");

      toast.error(
        t("notifications.switchFailedTitle", { defaultValue: "切换失败" }),
        {
          description: t("notifications.switchFailed", {
            defaultValue: "切换失败：{{error}}",
            error: detail,
          }),
          duration: 6000,
          action: {
            label: t("common.copy", { defaultValue: "复制" }),
            onClick: () => {
              navigator.clipboard?.writeText(detail).catch(() => undefined);
            },
          },
        },
      );
    },
  });
};

/** 更新会话置顶 / 标签（FEAT-04），乐观更新缓存 */
export const useSetSessionAnnotationMutation = () => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();
  type Input = {
    providerId: string;
    sourcePath: string;
    pinned: boolean;
    tags: string[];
  };
  const matches = (a: SessionAnnotation, input: Input) =>
    a.providerId === input.providerId && a.sourcePath === input.sourcePath;

  return useMutation({
    mutationFn: (input: Input) => sessionsApi.setAnnotation(input),
    onMutate: async (input) => {
      await queryClient.cancelQueries({
        queryKey: queryKeys.sessionAnnotations,
      });
      const previous = queryClient.getQueryData<SessionAnnotation[]>(
        queryKeys.sessionAnnotations,
      );
      queryClient.setQueryData<SessionAnnotation[]>(
        ["sessionAnnotations"],
        (current) => {
          const rest = (current ?? []).filter((a) => !matches(a, input));
          if (!input.pinned && input.tags.length === 0) return rest;
          return [...rest, { ...input, updatedAt: Date.now() }];
        },
      );
      return { previous };
    },
    onError: (error, _input, context) => {
      if (context?.previous) {
        queryClient.setQueryData(
          queryKeys.sessionAnnotations,
          context.previous,
        );
      }
      toast.error(extractErrorMessage(error) || t("common.error"));
    },
    onSettled: () => {
      void queryClient.invalidateQueries({
        queryKey: queryKeys.sessionAnnotations,
      });
    },
  });
};

export const useDeleteSessionMutation = () => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    mutationFn: async (input: DeleteSessionOptions) => {
      await sessionsApi.delete(input);
      return input;
    },
    onSuccess: async (input) => {
      queryClient.setQueryData<SessionMeta[]>(queryKeys.sessions, (current) =>
        (current ?? []).filter(
          (session) =>
            !(
              session.providerId === input.providerId &&
              session.sessionId === input.sessionId &&
              session.sourcePath === input.sourcePath
            ),
        ),
      );
      queryClient.removeQueries({
        queryKey: queryKeys.sessionMessagesFor(
          input.providerId,
          input.sourcePath,
        ),
      });

      await queryClient.invalidateQueries({ queryKey: queryKeys.sessions });

      toast.success(
        t("sessionManager.sessionDeleted", {
          defaultValue: "会话已删除",
        }),
      );
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("sessionManager.deleteFailed", {
          defaultValue: "删除会话失败: {{error}}",
          error: detail,
        }),
      );
    },
  });
};

export const useSaveSettingsMutation = () => {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: async (settings: Settings) => {
      await settingsApi.save(settings);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
    },
  });
};
