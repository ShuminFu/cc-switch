import { useCallback, useEffect, useMemo, useState } from "react";
import {
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import { arrayMove, sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";
import { providersApi, type AppId } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import type { ProvidersQueryData } from "@/lib/query/queries";

export function useDragSort(providers: Record<string, Provider>, appId: AppId) {
  const queryClient = useQueryClient();
  const { t, i18n } = useTranslation();

  // CCS-530: the dropped order is shown immediately (optimistic) and rolled
  // back if saving fails, instead of snapping back until the IPC returns.
  const [optimisticOrder, setOptimisticOrder] = useState<string[] | null>(null);
  useEffect(() => {
    setOptimisticOrder(null);
  }, [providers]);

  const baseSortedProviders = useMemo(() => {
    const locale =
      i18n.language === "zh"
        ? "zh-CN"
        : i18n.language === "zh-TW"
          ? "zh-TW"
          : "en-US";
    return Object.values(providers).sort((a, b) => {
      if (a.sortIndex !== undefined && b.sortIndex !== undefined) {
        return a.sortIndex - b.sortIndex;
      }
      if (a.sortIndex !== undefined) return -1;
      if (b.sortIndex !== undefined) return 1;

      const timeA = a.createdAt ?? 0;
      const timeB = b.createdAt ?? 0;
      if (timeA && timeB && timeA !== timeB) {
        return timeA - timeB;
      }

      return a.name.localeCompare(b.name, locale);
    });
  }, [providers, i18n.language]);

  const sortedProviders = useMemo(() => {
    if (!optimisticOrder) return baseSortedProviders;
    const rank = new Map(optimisticOrder.map((id, index) => [id, index]));
    return [...baseSortedProviders].sort(
      (a, b) =>
        (rank.get(a.id) ?? Number.MAX_SAFE_INTEGER) -
        (rank.get(b.id) ?? Number.MAX_SAFE_INTEGER),
    );
  }, [baseSortedProviders, optimisticOrder]);

  const sensors = useSensors(
    useSensor(PointerSensor, {
      activationConstraint: { distance: 8 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  );

  const handleDragEnd = useCallback(
    async (event: DragEndEvent) => {
      const { active, over } = event;
      if (!over || active.id === over.id) {
        return;
      }

      const oldIndex = sortedProviders.findIndex(
        (provider) => provider.id === active.id,
      );
      const newIndex = sortedProviders.findIndex(
        (provider) => provider.id === over.id,
      );

      if (oldIndex === -1 || newIndex === -1) {
        return;
      }

      const reordered = arrayMove(sortedProviders, oldIndex, newIndex);
      const updates = reordered.map((provider, index) => ({
        id: provider.id,
        sortIndex: index,
      }));

      const listKey = queryKeys.providers.list(appId);
      await queryClient.cancelQueries({ queryKey: listKey });
      const previous = queryClient.getQueryData<ProvidersQueryData>(listKey);
      setOptimisticOrder(reordered.map((provider) => provider.id));
      if (previous) {
        const sortIndexById = new Map(updates.map((u) => [u.id, u.sortIndex]));
        queryClient.setQueryData<ProvidersQueryData>(listKey, {
          ...previous,
          providers: Object.fromEntries(
            Object.entries(previous.providers).map(([id, provider]) => [
              id,
              sortIndexById.has(id)
                ? { ...provider, sortIndex: sortIndexById.get(id) }
                : provider,
            ]),
          ),
        });
      }

      try {
        await providersApi.updateSortOrder(updates, appId);
        await queryClient.invalidateQueries({
          queryKey: queryKeys.providers.list(appId),
        });

        // 刷新故障转移队列（因为队列顺序依赖 sort_index）
        await queryClient.invalidateQueries({
          queryKey: queryKeys.failover.queue(appId),
        });

        // 更新托盘菜单以反映新的排序（失败不影响主操作）
        try {
          await providersApi.updateTrayMenu();
        } catch (trayError) {
          console.error("Failed to update tray menu after sort", trayError);
          // 托盘菜单更新失败不影响排序成功
        }

        toast.success(t("provider.sortUpdated"), { closeButton: true });
      } catch (error) {
        console.error("Failed to update provider sort order", error);
        // Roll back the optimistic order.
        setOptimisticOrder(null);
        if (previous) {
          queryClient.setQueryData(listKey, previous);
        }
        toast.error(t("provider.sortUpdateFailed"));
      }
    },
    [sortedProviders, appId, queryClient, t],
  );

  return {
    sortedProviders,
    sensors,
    handleDragEnd,
  };
}
