import { useCallback } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { providersApi, uxApi, type AppId } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * Bulk provider actions (UX-05). A bulk delete moves every provider to the
 * trash and offers a single "Undo" that restores the whole batch.
 */
export function useBulkProviderActions(appId: AppId) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const refreshProviders = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: ["providers", appId] });
    await providersApi.updateTrayMenu().catch(() => undefined);
  }, [appId, queryClient]);

  const reportFailures = useCallback(
    (failed: { id: string; error: string }[]) => {
      if (failed.length === 0) return;
      toast.warning(t("ux.bulk.partialFailure", { count: failed.length }), {
        description: failed
          .map((f) => `${f.id}: ${f.error}`)
          .join("\n")
          .slice(0, 400),
      });
    },
    [t],
  );

  const deleteMany = useCallback(
    async (ids: string[]) => {
      try {
        const result = await uxApi.deleteProviders(appId, ids);
        await refreshProviders();
        await queryClient.invalidateQueries({ queryKey: ["trash"] });
        reportFailures(result.failed);
        if (result.deleted.length === 0) return result;
        const undo =
          result.trashIds.length > 0
            ? {
                label: t("common.undo"),
                onClick: async () => {
                  try {
                    const failed = await uxApi.restoreTrashItems(
                      result.trashIds,
                    );
                    await refreshProviders();
                    await queryClient.invalidateQueries({
                      queryKey: ["trash"],
                    });
                    reportFailures(failed);
                    toast.success(
                      t("ux.bulk.restored", {
                        count: result.trashIds.length - failed.length,
                      }),
                    );
                  } catch (error) {
                    toast.error(
                      t("notifications.restoreFailed", {
                        error: extractErrorMessage(error),
                      }),
                    );
                  }
                },
              }
            : undefined;
        toast.success(t("ux.bulk.deleted", { count: result.deleted.length }), {
          action: undo,
          duration: 8000,
        });
        return result;
      } catch (error) {
        toast.error(extractErrorMessage(error));
        return null;
      }
    },
    [appId, queryClient, refreshProviders, reportFailures, t],
  );

  const setFailover = useCallback(
    async (ids: string[], inQueue: boolean) => {
      try {
        const failed = await uxApi.setFailover(appId, ids, inQueue);
        await queryClient.invalidateQueries({
          queryKey: ["failoverQueue", appId],
        });
        await queryClient.invalidateQueries({
          queryKey: ["availableProvidersForFailover", appId],
        });
        await queryClient.invalidateQueries({ queryKey: ["providers", appId] });
        reportFailures(failed);
        toast.success(
          inQueue
            ? t("ux.bulk.addedToFailover", {
                count: ids.length - failed.length,
              })
            : t("ux.bulk.removedFromFailover", {
                count: ids.length - failed.length,
              }),
        );
      } catch (error) {
        toast.error(extractErrorMessage(error));
      }
    },
    [appId, queryClient, reportFailures, t],
  );

  const exportMany = useCallback(
    async (ids: string[]) => {
      try {
        const path = await uxApi.exportProviders(appId, ids);
        if (path) toast.success(t("ux.bulk.exported", { path }));
      } catch (error) {
        toast.error(extractErrorMessage(error));
      }
    },
    [appId, t],
  );

  const tagMany = useCallback(
    async (ids: string[], add: string[], remove: string[] = []) => {
      try {
        const failed = await uxApi.updateProviderTags(appId, ids, add, remove);
        await queryClient.invalidateQueries({ queryKey: ["providers", appId] });
        await queryClient.invalidateQueries({ queryKey: ["globalSearch"] });
        reportFailures(failed);
      } catch (error) {
        toast.error(extractErrorMessage(error));
      }
    },
    [appId, queryClient, reportFailures],
  );

  return { deleteMany, setFailover, exportMany, tagMany };
}
