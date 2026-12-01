/**
 * 故障转移队列管理组件
 *
 * 允许用户管理代理模式下的故障转移队列，支持：
 * - 添加/移除供应商
 * - 队列顺序基于首页供应商列表的 sort_index
 */

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  Plus,
  Trash2,
  Loader2,
  Info,
  AlertTriangle,
  ChevronUp,
  ChevronDown,
} from "lucide-react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { failoverApi, type RoutingStrategy } from "@/lib/api/failover";
import { providersApi } from "@/lib/api";
import { useProvidersQuery } from "@/lib/query/queries";
import { notifyError } from "@/lib/errors/notify";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Alert, AlertDescription } from "@/components/ui/alert";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import type { FailoverQueueItem } from "@/types/proxy";
import type { AppId } from "@/lib/api";
import {
  useFailoverQueue,
  useAvailableProvidersForFailover,
  useAddToFailoverQueue,
  useRemoveFromFailoverQueue,
  useAutoFailoverEnabled,
  useSetAutoFailoverEnabled,
} from "@/lib/query/failover";
import { queryKeys } from "@/lib/query/keys";

interface FailoverQueueManagerProps {
  appType: AppId;
  disabled?: boolean;
}

export function FailoverQueueManager({
  appType,
  disabled = false,
}: FailoverQueueManagerProps) {
  const { t } = useTranslation();
  const [selectedProviderId, setSelectedProviderId] = useState<string>("");

  // 故障转移开关状态（每个应用独立）
  const { data: isFailoverEnabled = false } = useAutoFailoverEnabled(appType);
  const { data: routingStrategy = "priority" } = useQuery({
    queryKey: queryKeys.routingStrategy(appType),
    queryFn: () => failoverApi.getRoutingStrategy(appType),
  });
  // 429 冷却中的供应商（PRX-F4）：仅故障转移开启时轮询
  const { data: cooldowns = {} } = useQuery({
    queryKey: queryKeys.rateLimitCooldowns(appType),
    queryFn: () => failoverApi.getRateLimitCooldowns(appType),
    enabled: isFailoverEnabled,
    refetchInterval: isFailoverEnabled ? 5000 : false,
  });
  const setRoutingStrategy = useMutation({
    mutationFn: (strategy: RoutingStrategy) =>
      failoverApi.setRoutingStrategy(appType, strategy),
    onSuccess: (strategy) =>
      queryClient.setQueryData(queryKeys.routingStrategy(appType), strategy),
    onError: (error) =>
      notifyError(t("proxy.failover.routing.saveFailed"), error),
  });
  const setFailoverEnabled = useSetAutoFailoverEnabled();

  // 查询数据
  const {
    data: queue,
    isLoading: isQueueLoading,
    error: queueError,
  } = useFailoverQueue(appType);
  const { data: availableProviders, isLoading: isProvidersLoading } =
    useAvailableProvidersForFailover(appType);
  const { data: providersData } = useProvidersQuery(appType);
  const queryClient = useQueryClient();
  const [isReordering, setIsReordering] = useState(false);

  /**
   * 调整队列顺序（UX-17）。队列顺序来自首页列表的 sort_index，因此在完整的
   * 供应商顺序里把该供应商挪到相邻队列成员的另一侧，再整体重新编号，
   * 首页列表会同步反映新的顺序。
   */
  const handleMove = async (providerId: string, direction: -1 | 1) => {
    if (!queue || !providersData) return;
    const queueIndex = queue.findIndex((q) => q.providerId === providerId);
    const neighbor = queue[queueIndex + direction];
    if (queueIndex === -1 || !neighbor) return;

    // 与后端 get_failover_queue 相同的排序：sort_index 为空排最后，再按 id
    const ordered = Object.values(providersData.providers).sort((a, b) => {
      const sa = a.sortIndex ?? 999999;
      const sb = b.sortIndex ?? 999999;
      return sa !== sb ? sa - sb : a.id.localeCompare(b.id);
    });
    const from = ordered.findIndex((p) => p.id === providerId);
    const to = ordered.findIndex((p) => p.id === neighbor.providerId);
    if (from === -1 || to === -1) return;
    const [moved] = ordered.splice(from, 1);
    ordered.splice(to, 0, moved);

    setIsReordering(true);
    try {
      await providersApi.updateSortOrder(
        ordered.map((p, index) => ({ id: p.id, sortIndex: index })),
        appType,
      );
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: queryKeys.providers(appType),
        }),
        queryClient.invalidateQueries({
          queryKey: queryKeys.failoverQueue(appType),
        }),
      ]);
    } catch (error) {
      notifyError(
        t("provider.sortUpdateFailed", { defaultValue: "排序更新失败" }),
        error,
      );
    } finally {
      setIsReordering(false);
    }
  };

  // Mutations
  const addToQueue = useAddToFailoverQueue();
  const removeFromQueue = useRemoveFromFailoverQueue();

  // 切换故障转移开关
  const handleToggleFailover = (enabled: boolean) => {
    setFailoverEnabled.mutate({ appType, enabled });
  };

  // 添加供应商到队列
  const handleAddProvider = async () => {
    if (!selectedProviderId) return;

    try {
      await addToQueue.mutateAsync({
        appType,
        providerId: selectedProviderId,
      });
      setSelectedProviderId("");
      toast.success(
        t("proxy.failoverQueue.addSuccess", "已添加到故障转移队列"),
        { closeButton: true },
      );
    } catch (error) {
      toast.error(
        t("proxy.failoverQueue.addFailed", "添加失败") + ": " + String(error),
      );
    }
  };

  // 从队列移除供应商
  const handleRemoveProvider = async (providerId: string) => {
    try {
      await removeFromQueue.mutateAsync({ appType, providerId });
      toast.success(
        t("proxy.failoverQueue.removeSuccess", "已从故障转移队列移除"),
        { closeButton: true },
      );
    } catch (error) {
      toast.error(
        t("proxy.failoverQueue.removeFailed", "移除失败") +
          ": " +
          String(error),
      );
    }
  };

  if (isQueueLoading) {
    return (
      <div className="flex items-center justify-center p-8">
        <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
      </div>
    );
  }

  if (queueError) {
    return (
      <Alert variant="destructive">
        <AlertTriangle className="h-4 w-4" />
        <AlertDescription>{String(queueError)}</AlertDescription>
      </Alert>
    );
  }

  return (
    <div className="space-y-4">
      {/* 自动故障转移开关 */}
      <div className="flex items-center justify-between p-4 rounded-lg bg-muted/50 border border-border/50">
        <div className="space-y-0.5">
          <div className="flex items-center gap-2">
            <span className="text-sm font-medium">
              {t("proxy.failover.autoSwitch", {
                defaultValue: "自动故障转移",
              })}
            </span>
            {isFailoverEnabled && (
              <span className="px-2 py-0.5 text-xs rounded-full bg-emerald-500/20 text-emerald-600 dark:text-emerald-400">
                {t("common.enabled", { defaultValue: "已开启" })}
              </span>
            )}
          </div>
          <p className="text-xs text-muted-foreground">
            {t("proxy.failover.autoSwitchDescription", {
              defaultValue:
                "开启后将立即切换到队列 P1，并在请求失败时自动切换到队列中的下一个供应商",
            })}
          </p>
        </div>
        <Switch
          checked={isFailoverEnabled}
          onCheckedChange={handleToggleFailover}
          disabled={disabled || setFailoverEnabled.isPending}
        />
      </div>

      {/* 路由策略（FEAT-08） */}
      <div className="flex items-center justify-between gap-4 p-4 rounded-lg bg-muted/50 border border-border/50">
        <div className="space-y-0.5 min-w-0">
          <span className="text-sm font-medium">
            {t("proxy.failover.routing.title")}
          </span>
          <p className="text-xs text-muted-foreground">
            {t(`proxy.failover.routing.description.${routingStrategy}`)}
          </p>
        </div>
        <Select
          value={routingStrategy}
          onValueChange={(value) =>
            setRoutingStrategy.mutate(value as RoutingStrategy)
          }
          disabled={disabled || setRoutingStrategy.isPending}
        >
          <SelectTrigger
            className="w-44 shrink-0"
            aria-label={t("proxy.failover.routing.title")}
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {(
              [
                "priority",
                "round_robin",
                "lowest_latency",
                "weighted",
                "cheapest",
              ] as const
            ).map((strategy) => (
              <SelectItem key={strategy} value={strategy}>
                {t(`proxy.failover.routing.option.${strategy}`)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      {/* 说明信息 */}
      <Alert className="border-blue-500/40 bg-blue-500/10">
        <Info className="h-4 w-4" />
        <AlertDescription className="text-sm">
          {t(
            "proxy.failoverQueue.info",
            "队列顺序与首页供应商列表顺序一致。当请求失败时，系统会按顺序依次尝试队列中的供应商。",
          )}
        </AlertDescription>
      </Alert>

      {/* 添加供应商 */}
      <div className="flex items-center gap-2">
        <Select
          value={selectedProviderId}
          onValueChange={setSelectedProviderId}
          disabled={disabled || isProvidersLoading}
        >
          <SelectTrigger className="flex-1">
            <SelectValue
              placeholder={t(
                "proxy.failoverQueue.selectProvider",
                "选择供应商添加到队列",
              )}
            />
          </SelectTrigger>
          <SelectContent>
            {availableProviders?.map((provider) => (
              <SelectItem key={provider.id} value={provider.id}>
                {provider.name}
                {provider.notes && (
                  <span className="ml-1 text-xs text-muted-foreground">
                    ({provider.notes})
                  </span>
                )}
              </SelectItem>
            ))}
            {(!availableProviders || availableProviders.length === 0) && (
              <div className="px-2 py-4 text-center text-sm text-muted-foreground">
                {t(
                  "proxy.failoverQueue.noAvailableProviders",
                  "没有可添加的供应商",
                )}
              </div>
            )}
          </SelectContent>
        </Select>
        <Button
          aria-label={t("a11y.addToQueue")}
          onClick={handleAddProvider}
          disabled={disabled || !selectedProviderId || addToQueue.isPending}
          size="icon"
          variant="outline"
        >
          {addToQueue.isPending ? (
            <Loader2 className="h-4 w-4 animate-spin" />
          ) : (
            <Plus className="h-4 w-4" />
          )}
        </Button>
      </div>

      {/* 队列列表 */}
      {!queue || queue.length === 0 ? (
        <div className="rounded-lg border border-dashed border-muted-foreground/40 p-8 text-center">
          <p className="text-sm text-muted-foreground">
            {t(
              "proxy.failoverQueue.empty",
              "故障转移队列为空。添加供应商以启用自动故障转移。",
            )}
          </p>
        </div>
      ) : (
        <div className="space-y-2">
          {queue.map((item, index) => (
            <QueueItem
              key={item.providerId}
              item={item}
              index={index}
              isLast={index === queue.length - 1}
              disabled={disabled || isReordering}
              onRemove={handleRemoveProvider}
              onMove={handleMove}
              isRemoving={removeFromQueue.isPending}
              cooldownSecs={cooldowns[item.providerId]}
              weight={
                routingStrategy === "weighted"
                  ? (providersData?.providers?.[item.providerId]?.meta
                      ?.routingWeight ?? 1)
                  : undefined
              }
              onWeightChange={(weight) =>
                void failoverApi
                  .setProviderRoutingWeight(appType, item.providerId, weight)
                  .then(() =>
                    queryClient.invalidateQueries({
                      queryKey: queryKeys.providers(appType),
                    }),
                  )
                  .catch((error) =>
                    notifyError(t("proxy.failover.routing.saveFailed"), error),
                  )
              }
            />
          ))}
        </div>
      )}

      {/* 队列说明 */}
      {queue && queue.length > 0 && (
        <p className="text-xs text-muted-foreground">
          {t(
            "proxy.failoverQueue.orderHint",
            "队列顺序与首页供应商列表顺序一致，可在此用上下箭头或在首页拖拽调整顺序。",
          )}
        </p>
      )}
    </div>
  );
}

interface QueueItemProps {
  item: FailoverQueueItem;
  index: number;
  isLast: boolean;
  disabled: boolean;
  onRemove: (providerId: string) => void;
  onMove: (providerId: string, direction: -1 | 1) => void;
  isRemoving: boolean;
  /** 上游限流冷却剩余秒数（PRX-F4） */
  cooldownSecs?: number;
  /** 加权路由策略下的权重；undefined 表示当前策略不使用权重（FEAT-08） */
  weight?: number;
  onWeightChange: (weight: number) => void;
}

function QueueItem({
  item,
  index,
  isLast,
  disabled,
  onRemove,
  onMove,
  isRemoving,
  cooldownSecs,
  weight,
  onWeightChange,
}: QueueItemProps) {
  const { t } = useTranslation();

  return (
    <div
      className={cn(
        "flex items-center gap-3 rounded-lg border bg-card p-3 transition-colors",
      )}
    >
      {/* 序号 */}
      <div className="flex h-6 w-6 items-center justify-center rounded-full bg-muted text-xs font-medium">
        {index + 1}
      </div>

      {/* 供应商名称 */}
      <div className="flex-1 min-w-0">
        <span className="text-sm font-medium truncate block">
          {item.providerName}
          {cooldownSecs !== undefined && cooldownSecs > 0 && (
            <span
              className="ml-2 rounded-full bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-600 dark:text-amber-400"
              title={t("proxy.failoverQueue.cooldownHint")}
            >
              {t("proxy.failoverQueue.cooldown", { seconds: cooldownSecs })}
            </span>
          )}
          {item.providerNotes && (
            <span className="ml-1 text-xs text-muted-foreground">
              ({item.providerNotes})
            </span>
          )}
        </span>
      </div>

      {/* 调整顺序（UX-17） */}
      <div className="flex items-center">
        {weight !== undefined && (
          <Select
            value={String(weight)}
            onValueChange={(value) => onWeightChange(Number(value))}
            disabled={disabled}
          >
            <SelectTrigger
              className="h-7 w-16 text-xs"
              aria-label={t("proxy.failover.routing.weight")}
              title={t("proxy.failover.routing.weight")}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {[1, 2, 3, 5, 10].map((w) => (
                <SelectItem key={w} value={String(w)}>
                  ×{w}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        <Button
          variant="ghost"
          size="icon"
          className="h-8 w-8 text-muted-foreground"
          onClick={() => onMove(item.providerId, -1)}
          disabled={disabled || index === 0}
          aria-label={t("proxy.failoverQueue.moveUp", "上移")}
        >
          <ChevronUp className="h-4 w-4" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="h-8 w-8 text-muted-foreground"
          onClick={() => onMove(item.providerId, 1)}
          disabled={disabled || isLast}
          aria-label={t("proxy.failoverQueue.moveDown", "下移")}
        >
          <ChevronDown className="h-4 w-4" />
        </Button>
      </div>

      {/* 删除按钮 */}
      <Button
        variant="ghost"
        size="icon"
        className="h-8 w-8 text-muted-foreground hover:text-destructive"
        onClick={() => onRemove(item.providerId)}
        disabled={disabled || isRemoving}
        aria-label={t("common.delete", "删除")}
      >
        {isRemoving ? (
          <Loader2 className="h-4 w-4 animate-spin" />
        ) : (
          <Trash2 className="h-4 w-4" />
        )}
      </Button>
    </div>
  );
}
