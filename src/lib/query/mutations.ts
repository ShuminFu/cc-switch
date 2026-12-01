import {
  useMutation,
  useQueryClient,
  type QueryClient,
  type QueryKey,
} from "@tanstack/react-query";
import { getAppCapabilities } from "@/config/appCapabilities";
import { getAppTraits, type AppTraits } from "@/config/appTraits";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { providersApi, sessionsApi, settingsApi, type AppId } from "@/lib/api";
import type { DeleteSessionOptions } from "@/lib/api/sessions";
import type { SwitchResult } from "@/lib/api/providers";
import type { Provider, SessionMeta, Settings } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { generateUUID } from "@/utils/uuid";
import { openclawKeys } from "@/hooks/useOpenClaw";
import { invalidateHermesProviderCaches } from "@/hooks/useHermes";
import { usageKeys } from "@/lib/query/usage";
import { CODEX_OFFICIAL_PROVIDER_ID } from "@/utils/providerCapabilities";
import { queryKeys } from "@/lib/query/keys";
import { logger } from "@/lib/log";

type ProviderCacheEvent = "addOrDelete" | "update" | "switch";
type CacheInvalidator = (queryClient: QueryClient) => Promise<unknown>;

const invalidateKeys =
  (...keys: QueryKey[]): CacheInvalidator =>
  async (queryClient) => {
    for (const queryKey of keys) {
      await queryClient.invalidateQueries({ queryKey });
    }
  };

/**
 * REF-10: app-specific caches to refresh after a provider change, on top of
 * the app's provider list (a table lookup instead of `appId` branches).
 */
const APP_PROVIDER_CACHES: Partial<
  Record<AppId, Partial<Record<ProviderCacheEvent, CacheInvalidator>>>
> = {
  "claude-desktop": {
    switch: invalidateKeys(
      queryKeys.proxy.status,
      queryKeys.claudeDesktopStatus,
    ),
  },
  // OpenCode: OMO / OMO Slim state, and the live provider ids for the buttons
  opencode: {
    addOrDelete: invalidateKeys(
      queryKeys.omo.currentProviderId,
      queryKeys.omo.providerCount,
      queryKeys.omoSlim.currentProviderId,
      queryKeys.omoSlim.providerCount,
    ),
    switch: invalidateKeys(
      queryKeys.opencodeLiveProviderIds,
      queryKeys.omo.currentProviderId,
      queryKeys.omoSlim.currentProviderId,
    ),
  },
  openclaw: {
    addOrDelete: invalidateKeys(openclawKeys.health),
    update: invalidateKeys(openclawKeys.health),
    switch: invalidateKeys(
      openclawKeys.liveProviderIds,
      openclawKeys.defaultModel,
      openclawKeys.health,
    ),
  },
  hermes: {
    addOrDelete: invalidateHermesProviderCaches,
    update: invalidateHermesProviderCaches,
    switch: invalidateHermesProviderCaches,
  },
};

async function invalidateAppProviderCaches(
  queryClient: QueryClient,
  appId: AppId,
  event: ProviderCacheEvent,
) {
  await APP_PROVIDER_CACHES[appId]?.[event]?.(queryClient);
}

/** Backend calls that seed an app's official provider (`officialSeed` trait). */
const OFFICIAL_SEEDS: Record<
  NonNullable<AppTraits["officialSeed"]>,
  { ensure: () => Promise<unknown>; providerId: string; missingMessage: string }
> = {
  claudeDesktop: {
    ensure: () => providersApi.ensureClaudeDesktopOfficialProvider(),
    providerId: "claude-desktop-official",
    missingMessage: "Claude Desktop official provider was not created",
  },
  codex: {
    ensure: () => providersApi.ensureCodexOfficialProvider(),
    providerId: CODEX_OFFICIAL_PROVIDER_ID,
    missingMessage: "Codex official provider was not created",
  },
};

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

      const seed = getAppTraits(appId).officialSeed;
      if (seed) {
        const requested = {
          claudeDesktop: ensureClaudeDesktopOfficialSeed,
          codex: ensureCodexOfficialSeed,
        }[seed];
        if (requested) {
          const { ensure, providerId, missingMessage } = OFFICIAL_SEEDS[seed];
          await ensure();
          const providers = await providersApi.getAll(appId);
          const officialProvider = providers[providerId];
          if (!officialProvider) {
            throw new Error(missingMessage);
          }
          return officialProvider;
        }
      }

      let id: string;

      if (getAppCapabilities(appId).additiveMode) {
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
        queryKey: queryKeys.providers.byApp(appId),
      });

      await invalidateAppProviderCaches(queryClient, appId, "addOrDelete");

      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        logger.error(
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
        queryKey: queryKeys.providers.byApp(appId),
      });
      await queryClient.invalidateQueries({
        queryKey: usageKeys.script(provider.id, appId),
      });
      if (variables.originalId && variables.originalId !== provider.id) {
        await queryClient.invalidateQueries({
          queryKey: usageKeys.script(variables.originalId, appId),
        });
      }
      await invalidateAppProviderCaches(queryClient, appId, "update");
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
    mutationFn: async (providerId: string) => {
      await providersApi.delete(providerId, appId);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp(appId),
      });

      await invalidateAppProviderCaches(queryClient, appId, "addOrDelete");

      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        logger.error(
          "Failed to update tray menu after deleting provider",
          trayError,
        );
      }
      // UX-05: the undo toast shown when the delete was scheduled already
      // confirmed it; no second "deleted" toast when it is committed.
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
    mutationFn: async (providerId: string): Promise<SwitchResult> => {
      return await providersApi.switch(providerId, appId);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.byApp(appId),
      });
      await invalidateAppProviderCaches(queryClient, appId, "switch");

      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        logger.error(
          "Failed to update tray menu after switching provider",
          trayError,
        );
      }
    },
    onError: (error: Error) => {
      const detail = extractErrorMessage(error) || t("common.unknown");

      toast.error(t("notifications.switchFailedTitle"), {
        description: t("notifications.switchFailed", {
          error: detail,
        }),
        duration: 6000,
        action: {
          label: t("common.copy"),
          onClick: () => {
            navigator.clipboard?.writeText(detail).catch(() => undefined);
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

      await queryClient.invalidateQueries({ queryKey: queryKeys.sessions });

      toast.success(t("sessionManager.sessionDeleted"));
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
