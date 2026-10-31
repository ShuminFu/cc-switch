import { useCallback, useRef } from "react";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import type { Provider } from "@/types";
import { piApi, providersApi, type AppId } from "@/lib/api";
import { liveProviderIdsKey, queryKeys } from "@/lib/query/keys";
import { appHas } from "@/config/apps";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  buildDuplicateProvider,
  generateUniqueProviderCopyKey,
  sortShiftForInsert,
  type DuplicateProviderInput,
} from "@/utils/providerDuplicate";

const liveProviderIdsFetcher = (appId: AppId) => {
  switch (appId) {
    case "opencode":
      return () => providersApi.getOpenCodeLiveProviderIds();
    case "openclaw":
      return () => providersApi.getOpenClawLiveProviderIds();
    case "hermes":
      return () => providersApi.getHermesLiveProviderIds();
    default:
      return null;
  }
};

/**
 * Provider keys already present in an additive app's live config, read
 * through the shared query cache; `null` for apps that replace the live config.
 */
const loadLiveProviderIds = async (
  queryClient: QueryClient,
  appId: AppId,
): Promise<string[] | null> => {
  if (!appHas(appId, "additiveLiveConfig")) return null;
  if (appId === "pi") {
    // Pi's enabled providers are part of its current state (upstream #6064).
    const state = await queryClient.ensureQueryData({
      queryKey: queryKeys.pi.currentState,
      queryFn: () => piApi.getCurrentState(),
    });
    return state.enabledProviderIds;
  }
  const liveKey = liveProviderIdsKey(appId);
  const liveFetcher = liveProviderIdsFetcher(appId);
  if (!liveKey || !liveFetcher) return null;
  return queryClient.ensureQueryData({
    queryKey: liveKey,
    queryFn: liveFetcher,
  });
};

/**
 * Duplicate a provider (FE-ARCH-43). The copy is added first; sibling sort
 * indices are shifted only after the add succeeded, against a fresh provider
 * list, so a failed add leaves the order untouched. Duplicates run one at a
 * time so two quick clicks cannot race on the same stale map.
 */
export function useDuplicateProvider(
  activeApp: AppId,
  providers: Record<string, Provider>,
  addProvider: (provider: DuplicateProviderInput) => Promise<Provider | void>,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const chain = useRef<Promise<unknown>>(Promise.resolve());

  const run = useCallback(
    async (provider: Provider) => {
      const duplicated = buildDuplicateProvider(
        provider,
        t("provider.duplicateName", {
          name: provider.name,
          defaultValue: "{{name}} copy",
        }),
      );

      if (appHas(activeApp, "additiveLiveConfig")) {
        let liveProviderIds: string[] = [];
        try {
          liveProviderIds =
            (await loadLiveProviderIds(queryClient, activeApp)) ?? [];
        } catch (error) {
          console.error(
            "[Providers] Failed to load live provider IDs for duplication",
            error,
          );
          const errorMessage = extractErrorMessage(error);
          toast.error(
            t("provider.duplicateLiveIdsLoadFailed", {
              defaultValue:
                "Failed to read provider keys from the config. Fix the config and try again",
            }) + (errorMessage ? `: ${errorMessage}` : ""),
          );
          return;
        }
        duplicated.providerKey = generateUniqueProviderCopyKey(
          provider.id,
          Array.from(new Set([...Object.keys(providers), ...liveProviderIds])),
        );
        duplicated.addToLive = false;
      }

      // addProvider toasts its own failure; nothing else has changed yet.
      let created: Provider | void;
      try {
        created = await addProvider(duplicated);
      } catch {
        return;
      }

      const insertedIndex = duplicated.sortIndex;
      if (insertedIndex === undefined) return;

      try {
        const fresh = await providersApi.getAll(activeApp);
        const excludeIds = [provider.id];
        if (created && created.id) excludeIds.push(created.id);
        const updates = sortShiftForInsert(fresh, insertedIndex, excludeIds);
        if (updates.length > 0) {
          await providersApi.updateSortOrder(updates, activeApp);
          await queryClient.invalidateQueries({
            queryKey: queryKeys.providers.byApp(activeApp),
          });
        }
      } catch (error) {
        console.error("[Providers] Failed to update sort order", error);
        toast.error(
          t("provider.sortUpdateFailed", {
            defaultValue: "Failed to update the sort order",
          }),
        );
      }
    },
    [activeApp, addProvider, providers, queryClient, t],
  );

  return useCallback(
    (provider: Provider) => {
      const next = chain.current.then(() => run(provider));
      chain.current = next.catch(() => undefined);
      return next;
    },
    [run],
  );
}
