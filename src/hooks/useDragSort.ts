import { useCallback, useMemo, useState } from "react";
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
import { logger } from "@/lib/log";

const POINTER_SENSOR_OPTIONS = { activationConstraint: { distance: 8 } };
const KEYBOARD_SENSOR_OPTIONS = {
  coordinateGetter: sortableKeyboardCoordinates,
};

type ProvidersCache = {
  providers: Record<string, Provider>;
  currentProviderId: string;
};

export function useDragSort(providers: Record<string, Provider>, appId: AppId) {
  const queryClient = useQueryClient();
  const { t, i18n } = useTranslation();

  // UX-10: the order the user just dropped, shown until `providers` changes
  // (the optimistic cache update or the refetch) or the save fails.
  const [optimistic, setOptimistic] = useState<{
    order: string[];
    base: Record<string, Provider>;
  } | null>(null);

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
    if (!optimistic || optimistic.base !== providers) {
      return baseSortedProviders;
    }
    const rank = new Map(optimistic.order.map((id, i) => [id, i]));
    return [...baseSortedProviders].sort(
      (a, b) =>
        (rank.get(a.id) ?? Number.MAX_SAFE_INTEGER) -
        (rank.get(b.id) ?? Number.MAX_SAFE_INTEGER),
    );
  }, [baseSortedProviders, optimistic, providers]);

  // PERF-11: constant options keep `sensors` (and the dnd context every card
  // subscribes to) stable across renders.
  const sensors = useSensors(
    useSensor(PointerSensor, POINTER_SENSOR_OPTIONS),
    useSensor(KeyboardSensor, KEYBOARD_SENSOR_OPTIONS),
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

      // UX-10: optimistic — the new order shows at once; a failed save rolls
      // the cache back. No success toast on every drag.
      setOptimistic({ order: reordered.map((p) => p.id), base: providers });
      const providersKey = queryKeys.providers.byApp(appId);
      await queryClient.cancelQueries({ queryKey: providersKey });
      const snapshot = queryClient.getQueryData(providersKey);
      const sortIndexById = new Map(updates.map((u) => [u.id, u.sortIndex]));
      queryClient.setQueryData<ProvidersCache>(providersKey, (old) =>
        old
          ? {
              ...old,
              providers: Object.fromEntries(
                Object.entries(old.providers).map(([id, provider]) => [
                  id,
                  sortIndexById.has(id)
                    ? { ...provider, sortIndex: sortIndexById.get(id) }
                    : provider,
                ]),
              ),
            }
          : old,
      );

      try {
        await providersApi.updateSortOrder(updates, appId);
      } catch (error) {
        logger.error("Failed to update provider sort order", error);
        queryClient.setQueryData(providersKey, snapshot);
        setOptimistic(null);
        toast.error(t("provider.sortUpdateFailed"));
        return;
      }

      void queryClient.invalidateQueries({ queryKey: providersKey });
      // 刷新故障转移队列（因为队列顺序依赖 sort_index）
      void queryClient.invalidateQueries({
        queryKey: queryKeys.failover.queue(appId),
      });
      // 更新托盘菜单以反映新的排序（失败不影响主操作）
      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        logger.error("Failed to update tray menu after sort", trayError);
      }
    },
    [sortedProviders, providers, appId, queryClient, t],
  );

  return {
    sortedProviders,
    sensors,
    handleDragEnd,
  };
}
