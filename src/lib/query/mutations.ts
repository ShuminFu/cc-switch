import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  isGeminiSettingsInvalidError,
  requestGeminiSettingsRepair,
} from "@/lib/geminiSettingsRepair";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { providersApi, sessionsApi, settingsApi, type AppId } from "@/lib/api";
import type { DeleteSessionOptions } from "@/lib/api/sessions";
import type { SettingsPatch } from "@/lib/api/settings";
import type { SwitchResult } from "@/lib/api/providers";
import type { Provider, SessionMeta, Settings } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { generateUUID } from "@/utils/uuid";
import { openclawKeys } from "@/hooks/useOpenClaw";
import { invalidateHermesProviderCaches } from "@/hooks/useHermes";
import { usageKeys } from "@/lib/query/usage";
import { CODEX_OFFICIAL_PROVIDER_ID } from "@/utils/providerCapabilities";
import { invalidateProviderScope, queryKeys } from "@/lib/query/keys";
import { copyText } from "@/lib/clipboard";
import { SILENT_MUTATION } from "./mutationErrors";

export const useAddProviderMutation = (appId: AppId) => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    meta: SILENT_MUTATION,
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
      // `rest` can still carry a providerKey from callers' extra fields.
      delete (newProvider as Provider & { providerKey?: string }).providerKey;

      await providersApi.add(newProvider, appId, addToLive);
      return newProvider;
    },
    onSuccess: async () => {
      await invalidateProviderScope(queryClient, appId);

      if (appId === "opencode") {
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omo.currentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omo.providerCount,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlim.currentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlim.providerCount,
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

      toast.success(t("notifications.providerAdded"), {
        closeButton: true,
      });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("notifications.addFailed", {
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
    meta: SILENT_MUTATION,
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
      await invalidateProviderScope(queryClient, appId);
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
      toast.success(t("notifications.updateSuccess"), {
        closeButton: true,
      });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("notifications.updateFailed", {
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
    meta: SILENT_MUTATION,
    mutationFn: async (providerId: string) => {
      await providersApi.delete(providerId, appId);
    },
    onSuccess: async () => {
      await invalidateProviderScope(queryClient, appId);
      // The backend removed the provider's project bindings (CCS-1020).
      await queryClient.invalidateQueries({
        queryKey: queryKeys.projectBindings,
      });

      if (appId === "opencode") {
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omo.currentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omo.providerCount,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlim.currentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlim.providerCount,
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

      toast.success(t("notifications.deleteSuccess"), {
        closeButton: true,
      });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("notifications.deleteFailed", {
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
    meta: SILENT_MUTATION,
    mutationFn: async (providerId: string): Promise<SwitchResult> => {
      return await providersApi.switch(providerId, appId);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.list(appId),
      });
      if (appId === "claude-desktop") {
        await queryClient.invalidateQueries({
          queryKey: queryKeys.proxy.status,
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
          queryKey: queryKeys.omo.currentProviderId,
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.omoSlim.currentProviderId,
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
      // Unparseable ~/.gemini/settings.json: the fix-or-reset dialog takes
      // over from the toast when it is mounted (CCS-411).
      if (
        isGeminiSettingsInvalidError(error) &&
        requestGeminiSettingsRepair()
      ) {
        return;
      }
      const detail = extractErrorMessage(error) || t("common.unknown");

      toast.error(t("notifications.switchFailedTitle"), {
        description: t("notifications.switchFailed", {
          error: detail,
        }),
        duration: 6000,
        action: {
          label: t("common.copy"),
          onClick: () => {
            copyText(detail).catch(() => undefined);
          },
        },
      });
    },
  });
};

export const useDeleteSessionMutation = () => {
  const queryClient = useQueryClient();
  const { t } = useTranslation();

  return useMutation({
    meta: SILENT_MUTATION,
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
        queryKey: queryKeys.sessionMessages(input.providerId, input.sourcePath),
      });

      // The session is gone once the call succeeds; the refetch only
      // refreshes the rest of the list (CCS-1401).
      toast.success(t("sessionManager.sessionDeleted"));
      await queryClient.invalidateQueries({ queryKey: queryKeys.sessions });
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");
      toast.error(
        t("sessionManager.deleteFailed", {
          error: detail,
        }),
      );
    },
  });
};

/** Key-level settings update (CCS-1028); the caller reports failures. */
export const usePatchSettingsMutation = () => {
  const queryClient = useQueryClient();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: (patch: SettingsPatch) => settingsApi.patch(patch),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
    },
  });
};

export const useSaveSettingsMutation = () => {
  const queryClient = useQueryClient();

  return useMutation({
    meta: SILENT_MUTATION,
    mutationFn: async (settings: Settings) => {
      await settingsApi.save(settings);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
    },
  });
};
