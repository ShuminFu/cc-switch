import { useCallback, useMemo } from "react";
import {
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import { arrayMove, sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";
import { providersApi, type AppId } from "@/lib/api";
import { notifyError } from "@/lib/errors/notify";
import type { ProvidersQueryData } from "@/lib/query/queries";
import { queryKeys } from "@/lib/query/keys";

export function useDragSort(providers: Record<string, Provider>, appId: AppId) {
  const queryClient = useQueryClient();
  const { t, i18n } = useTranslation();

  const sortedProviders = useMemo(() => {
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

      // 乐观更新（UX-15）：立即写入新的 sortIndex，避免放下后先弹回原位再跳到新位置；
      // 失败时回滚到旧数据并提示。成功不再弹 toast（每次拖拽都提示是噪音）。
      const queryKey = ["providers", appId];
      await queryClient.cancelQueries({ queryKey });
      const previous = queryClient.getQueryData<ProvidersQueryData>(queryKey);
      if (previous) {
        const sortIndexById = new Map(updates.map((u) => [u.id, u.sortIndex]));
        const nextProviders: Record<string, Provider> = {};
        for (const [id, provider] of Object.entries(previous.providers)) {
          const sortIndex = sortIndexById.get(id);
          nextProviders[id] =
            sortIndex === undefined ? provider : { ...provider, sortIndex };
        }
        queryClient.setQueryData<ProvidersQueryData>(queryKey, {
          ...previous,
          providers: nextProviders,
        });
      }

      try {
        await providersApi.updateSortOrder(updates, appId);
      } catch (error) {
        if (previous) {
          queryClient.setQueryData(queryKey, previous);
        }
        console.error("Failed to update provider sort order", error);
        notifyError(
          t("provider.sortUpdateFailed", {
            defaultValue: "排序更新失败",
          }),
          error,
        );
        return;
      }

      await queryClient.invalidateQueries({ queryKey });
      // 刷新故障转移队列（因为队列顺序依赖 sort_index）
      await queryClient.invalidateQueries({
        queryKey: queryKeys.failoverQueue(appId),
      });

      // 更新托盘菜单以反映新的排序（失败不影响主操作）
      try {
        await providersApi.updateTrayMenu();
      } catch (trayError) {
        console.error("Failed to update tray menu after sort", trayError);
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
