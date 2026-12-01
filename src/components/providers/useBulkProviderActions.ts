import { useCallback, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { providersApi } from "@/lib/api/providers";
import { failoverApi } from "@/lib/api/failover";
import { queryKeys } from "@/lib/query/keys";
import { openclawKeys } from "@/hooks/useOpenClaw";
import { hermesKeys, invalidateHermesProviderCaches } from "@/hooks/useHermes";
import { notifyError } from "@/lib/errors/notify";
import { copyText } from "@/lib/clipboard";

export type BulkAction =
  | "delete"
  | "addToFailover"
  | "removeFromFailover"
  | "addToConfig"
  | "removeFromConfig"
  | "export";

/** 逐个执行，收集成功项与第一条错误（后端命令都是单项的） */
async function runEach<T>(
  items: T[],
  fn: (item: T) => Promise<unknown>,
): Promise<{ done: T[]; failed: T[]; error: unknown }> {
  const done: T[] = [];
  const failed: T[] = [];
  let error: unknown = null;
  for (const item of items) {
    try {
      await fn(item);
      done.push(item);
    } catch (e) {
      failed.push(item);
      error ??= e;
    }
  }
  return { done, failed, error };
}

/**
 * 供应商列表的批量操作（UX-F4）。只复用现有的单项命令：
 * 删除（带 8 秒撤销，按原样重新添加）、加入/移出故障转移队列、
 * 加入/移出 live 配置（累加模式应用）、导出为 JSON（复制到剪贴板）。
 */
export function useBulkProviderActions(appId: AppId) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [pending, setPending] = useState<BulkAction | null>(null);

  const refreshProviders = useCallback(async () => {
    await queryClient.invalidateQueries({
      queryKey: queryKeys.providers(appId),
    });
    if (appId === "opencode") {
      await queryClient.invalidateQueries({
        queryKey: queryKeys.opencodeLiveProviderIds,
      });
      await queryClient.invalidateQueries({ queryKey: ["omo"] });
      await queryClient.invalidateQueries({ queryKey: ["omo-slim"] });
    } else if (appId === "openclaw") {
      await queryClient.invalidateQueries({
        queryKey: openclawKeys.liveProviderIds,
      });
      await queryClient.invalidateQueries({ queryKey: openclawKeys.health });
    } else if (appId === "hermes") {
      await queryClient.invalidateQueries({
        queryKey: hermesKeys.liveProviderIds,
      });
      await invalidateHermesProviderCaches(queryClient);
    }
    await providersApi.updateTrayMenu().catch(() => {});
  }, [appId, queryClient]);

  const reportFailures = useCallback(
    (failed: Provider[], error: unknown) => {
      if (failed.length === 0) return;
      notifyError(
        t("providerBulk.partialFailure", {
          count: failed.length,
          names: failed.map((p) => p.name).join(", "),
        }),
        error,
      );
    },
    [t],
  );

  const run = useCallback(
    async (action: BulkAction, body: () => Promise<void>) => {
      setPending(action);
      try {
        await body();
      } finally {
        setPending(null);
      }
    },
    [],
  );

  const deleteMany = useCallback(
    (providers: Provider[]) =>
      run("delete", async () => {
        const { done, failed, error } = await runEach(providers, (p) =>
          providersApi.delete(p.id, appId),
        );
        await refreshProviders();
        reportFailures(failed, error);
        if (done.length === 0) return;
        toast.success(t("providerBulk.deleted", { count: done.length }), {
          closeButton: true,
          duration: 8000,
          action: {
            label: t("common.undo", { defaultValue: "撤销" }),
            onClick: () => {
              void (async () => {
                // 原样恢复：id、名称、排序与 settingsConfig 均保持不变（同 UX-12）
                const restore = await runEach(done, (p) =>
                  providersApi.add(p, appId, false),
                );
                await refreshProviders();
                if (restore.failed.length > 0) {
                  notifyError(
                    t("notifications.undoFailed", {
                      defaultValue: "撤销失败",
                    }),
                    restore.error,
                  );
                }
              })();
            },
          },
        });
      }),
    [appId, refreshProviders, reportFailures, run, t],
  );

  const setFailoverMembership = useCallback(
    (providers: Provider[], add: boolean) =>
      run(add ? "addToFailover" : "removeFromFailover", async () => {
        const { done, failed, error } = await runEach(providers, (p) =>
          add
            ? failoverApi.addToFailoverQueue(appId, p.id)
            : failoverApi.removeFromFailoverQueue(appId, p.id),
        );
        await queryClient.invalidateQueries({
          queryKey: queryKeys.failoverQueue(appId),
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.availableProvidersForFailover(appId),
        });
        await queryClient.invalidateQueries({
          queryKey: queryKeys.providers(appId),
        });
        reportFailures(failed, error);
        if (done.length > 0) {
          toast.success(
            t(
              add
                ? "providerBulk.addedToFailover"
                : "providerBulk.removedFromFailover",
              { count: done.length },
            ),
            { closeButton: true },
          );
        }
      }),
    [appId, queryClient, reportFailures, run, t],
  );

  const setConfigMembership = useCallback(
    (providers: Provider[], add: boolean) =>
      run(add ? "addToConfig" : "removeFromConfig", async () => {
        // 累加模式应用里「启用」即写入 live 配置，与卡片上的启用按钮一致
        const { done, failed, error } = await runEach(providers, (p) =>
          add
            ? providersApi.switch(p.id, appId)
            : providersApi.removeFromLiveConfig(p.id, appId),
        );
        await refreshProviders();
        reportFailures(failed, error);
        if (done.length > 0) {
          toast.success(
            t(
              add
                ? "providerBulk.addedToConfig"
                : "providerBulk.removedFromConfig",
              { count: done.length },
            ),
            { closeButton: true },
          );
        }
      }),
    [appId, refreshProviders, reportFailures, run, t],
  );

  const exportMany = useCallback(
    (providers: Provider[]) =>
      run("export", async () => {
        try {
          await copyText(JSON.stringify(providers, null, 2));
          toast.success(
            t("providerBulk.exported", { count: providers.length }),
            {
              description: t("providerBulk.exportedHint"),
              closeButton: true,
            },
          );
        } catch (error) {
          notifyError(t("providerBulk.exportFailed"), error);
        }
      }),
    [run, t],
  );

  return {
    pending,
    deleteMany,
    addToFailover: (providers: Provider[]) =>
      setFailoverMembership(providers, true),
    removeFromFailover: (providers: Provider[]) =>
      setFailoverMembership(providers, false),
    addToConfig: (providers: Provider[]) =>
      setConfigMembership(providers, true),
    removeFromConfig: (providers: Provider[]) =>
      setConfigMembership(providers, false),
    exportMany,
  };
}
