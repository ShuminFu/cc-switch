import { CSS } from "@dnd-kit/utilities";
import { DndContext, closestCenter } from "@dnd-kit/core";
import {
  SortableContext,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { AnimatePresence, motion } from "framer-motion";
import { AlertTriangle, Search, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { providersApi } from "@/lib/api/providers";
import { useDragSort } from "@/hooks/useDragSort";
import {
  useOpenClawLiveProviderIds,
  useOpenClawDefaultModel,
} from "@/hooks/useOpenClaw";
import {
  useHermesLiveProviderIds,
  useHermesModelConfig,
} from "@/hooks/useHermes";
import { useStreamCheck } from "@/hooks/useStreamCheck";
import { ProviderCard } from "@/components/providers/ProviderCard";
import { ProviderEmptyState } from "@/components/providers/ProviderEmptyState";
import {
  useAutoFailoverEnabled,
  useFailoverQueue,
  useAddToFailoverQueue,
  useRemoveFromFailoverQueue,
} from "@/lib/query/failover";
import {
  useCurrentOmoProviderId,
  useCurrentOmoSlimProviderId,
} from "@/lib/query/omo";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { isTextEditableTarget } from "@/utils/domUtils";
import { matchesSearch, providerConfigSearchFields } from "@/lib/listSearch";
import { queryKeys } from "@/lib/query/keys";
import { getAppTraits, type AppTraits } from "@/config/appTraits";
import { providerDeleteScope, usePendingDeletes } from "@/lib/undoableDelete";
import { useAppProvidersHealth } from "@/lib/query/failover";
import type { ProviderHealth } from "@/types/proxy";

/** "Import current config" per `importSource` trait; resolves whether anything was imported. */
const IMPORTERS: Record<
  AppTraits["importSource"],
  (appId: AppId) => Promise<boolean>
> = {
  liveDefault: (appId) => providersApi.importDefault(appId),
  opencodeLive: async () => (await providersApi.importOpenCodeFromLive()) > 0,
  openclawLive: async () => (await providersApi.importOpenClawFromLive()) > 0,
  hermesLive: async () => (await providersApi.importHermesFromLive()) > 0,
  claudeCode: async () =>
    (await providersApi.importClaudeDesktopFromClaude()) > 0,
};

interface ProviderListProps {
  providers: Record<string, Provider>;
  currentProviderId: string;
  appId: AppId;
  onSwitch: (provider: Provider) => void;
  onEdit: (provider: Provider) => void;
  onDelete: (provider: Provider) => void;
  onRemoveFromConfig?: (provider: Provider) => void;
  onDisableOmo?: () => void;
  onDisableOmoSlim?: () => void;
  onDuplicate: (provider: Provider) => void;
  onConfigureUsage?: (provider: Provider) => void;
  onOpenWebsite: (url: string) => void;
  onOpenTerminal?: (provider: Provider) => void;
  onCreate?: () => void;
  isLoading?: boolean;
  isProxyRunning?: boolean; // 代理服务运行状态
  isProxyTakeover?: boolean; // 代理接管模式（Live配置已被接管）
  activeProviderId?: string; // 代理当前实际使用的供应商 ID（用于故障转移模式下标注绿色边框）
  onSetAsDefault?: (provider: Provider) => void; // OpenClaw: set as default model
}

export function ProviderList({
  providers,
  currentProviderId,
  appId,
  onSwitch,
  onEdit,
  onDelete,
  onRemoveFromConfig,
  onDisableOmo,
  onDisableOmoSlim,
  onDuplicate,
  onConfigureUsage,
  onOpenWebsite,
  onOpenTerminal,
  onCreate,
  isLoading = false,
  isProxyRunning = false,
  isProxyTakeover = false,
  activeProviderId,
  onSetAsDefault,
}: ProviderListProps) {
  const { t } = useTranslation();
  const traits = getAppTraits(appId);
  const { checkProvider, isChecking } = useStreamCheck(appId);
  // PERF-11: one batched health query per app, only while the proxy is
  // running and this app is taken over (no health IPC otherwise).
  const { data: healthById } = useAppProvidersHealth(
    appId,
    isProxyRunning && isProxyTakeover,
  );
  // Parent callbacks are often inline; keep the identities the memoized
  // cards see stable so a poll re-renders only cards whose data changed.
  const stableOnSwitch = useStableCallback(onSwitch);
  const stableOnEdit = useStableCallback(onEdit);
  const stableOnDelete = useStableCallback(onDelete);
  const stableOnDuplicate = useStableCallback(onDuplicate);
  const stableOnOpenWebsite = useStableCallback(onOpenWebsite);
  const stableOnRemoveFromConfig =
    useOptionalStableCallback(onRemoveFromConfig);
  const stableOnDisableOmo = useOptionalStableCallback(onDisableOmo);
  const stableOnDisableOmoSlim = useOptionalStableCallback(onDisableOmoSlim);
  const stableOnConfigureUsage = useOptionalStableCallback(onConfigureUsage);
  const stableOnOpenTerminal = useOptionalStableCallback(onOpenTerminal);
  const stableOnSetAsDefault = useOptionalStableCallback(onSetAsDefault);

  // UX-05: providers in their undo window are hidden
  const pendingDeletes = usePendingDeletes(providerDeleteScope(appId));
  const visibleProviders = useMemo(() => {
    if (pendingDeletes.size === 0) return providers;
    return Object.fromEntries(
      Object.entries(providers).filter(([id]) => !pendingDeletes.has(id)),
    );
  }, [providers, pendingDeletes]);
  const { sortedProviders, sensors, handleDragEnd } = useDragSort(
    visibleProviders,
    appId,
  );

  const { data: opencodeLiveIds } = useQuery({
    queryKey: queryKeys.opencodeLiveProviderIds,
    queryFn: () => providersApi.getOpenCodeLiveProviderIds(),
    enabled: traits.liveProviderIds === "opencode",
  });

  // OpenClaw: 查询 live 配置中的供应商 ID 列表，用于判断 isInConfig
  const { data: openclawLiveIds } = useOpenClawLiveProviderIds(
    traits.liveProviderIds === "openclaw",
  );

  // Hermes: 查询 live 配置中的供应商 ID 列表，用于判断 isInConfig
  const { data: hermesLiveIds } = useHermesLiveProviderIds(
    traits.liveProviderIds === "hermes",
  );

  // Hermes: 读取当前 model.provider，用于判断哪个供应商是"当前激活"（高亮）
  const usesModelProvider = traits.activeProvider === "modelProvider";
  const { data: hermesModelConfig } = useHermesModelConfig(usesModelProvider);
  const hermesCurrentProviderId = hermesModelConfig?.provider;

  // 判断供应商是否已添加到配置（累加模式应用：OpenCode/OpenClaw/Hermes）
  const isProviderInConfig = useCallback(
    (providerId: string): boolean => {
      const source = traits.liveProviderIds;
      if (!source) return true; // 其他应用始终返回 true
      const liveIds = {
        opencode: opencodeLiveIds,
        openclaw: openclawLiveIds,
        hermes: hermesLiveIds,
      }[source];
      return liveIds?.includes(providerId) ?? false;
    },
    [traits.liveProviderIds, opencodeLiveIds, openclawLiveIds, hermesLiveIds],
  );

  // OpenClaw: query default model to determine which provider is default
  const usesDefaultModel = traits.activeProvider === "defaultModel";
  const { data: openclawDefaultModel } =
    useOpenClawDefaultModel(usesDefaultModel);

  const isProviderDefaultModel = useCallback(
    (providerId: string): boolean => {
      if (!usesDefaultModel || !openclawDefaultModel?.primary) return false;
      return openclawDefaultModel.primary.startsWith(providerId + "/");
    },
    [usesDefaultModel, openclawDefaultModel],
  );

  // 故障转移相关
  const { data: isAutoFailoverEnabled } = useAutoFailoverEnabled(appId);
  const { data: failoverQueue } = useFailoverQueue(appId);
  const addToQueue = useAddToFailoverQueue();
  const removeFromQueue = useRemoveFromFailoverQueue();

  const isFailoverModeActive =
    isProxyTakeover === true && isAutoFailoverEnabled === true;

  const { data: currentOmoId } = useCurrentOmoProviderId(traits.omoProviders);
  const { data: currentOmoSlimId } = useCurrentOmoSlimProviderId(
    traits.omoProviders,
  );

  const getFailoverPriority = useCallback(
    (providerId: string): number | undefined => {
      if (!isFailoverModeActive || !failoverQueue) return undefined;
      const index = failoverQueue.findIndex(
        (item) => item.providerId === providerId,
      );
      return index >= 0 ? index + 1 : undefined;
    },
    [isFailoverModeActive, failoverQueue],
  );

  const isInFailoverQueue = useCallback(
    (providerId: string): boolean => {
      if (!isFailoverModeActive || !failoverQueue) return false;
      return failoverQueue.some((item) => item.providerId === providerId);
    },
    [isFailoverModeActive, failoverQueue],
  );

  const handleToggleFailover = useCallback(
    (providerId: string, enabled: boolean) => {
      if (enabled) {
        addToQueue.mutate({ appType: appId, providerId });
      } else {
        removeFromQueue.mutate({ appType: appId, providerId });
      }
    },
    [appId, addToQueue, removeFromQueue],
  );

  const [searchTerm, setSearchTerm] = useState("");
  const [isSearchOpen, setIsSearchOpen] = useState(false);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const { data: claudeDesktopStatus } = useQuery({
    queryKey: queryKeys.claudeDesktopStatus,
    queryFn: () => providersApi.getClaudeDesktopStatus(),
    enabled: traits.claudeDesktopBridge,
    refetchInterval: traits.claudeDesktopBridge ? 5000 : false,
  });

  // 连通性检查不发真实请求、无封号/计费风险，直接执行（无需确认弹窗）。
  const handleTest = useCallback(
    (provider: Provider) => {
      void checkProvider(provider.id, provider.name);
    },
    [checkProvider],
  );

  // PERF-11: mutation results change identity on every render
  const stableOnToggleFailover = useStableCallback(handleToggleFailover);
  const stableOnTest = useStableCallback(handleTest);

  // Import current live config as default provider
  const queryClient = useQueryClient();
  const importMutation = useMutation({
    mutationFn: (): Promise<boolean> => IMPORTERS[traits.importSource](appId),
    onSuccess: (imported) => {
      if (imported) {
        void queryClient.invalidateQueries({
          queryKey: queryKeys.providers.byApp(appId),
        });
        if (traits.claudeDesktopBridge) {
          void queryClient.invalidateQueries({
            queryKey: queryKeys.claudeDesktopStatus,
          });
        }
        toast.success(t("provider.importCurrentDescription"));
      } else {
        toast.info(t("provider.noProviders"));
      }
    },
    onError: (error: Error) => {
      toast.error(error.message);
    },
  });

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;

      const key = event.key.toLowerCase();
      if ((event.metaKey || event.ctrlKey) && key === "f") {
        // 正在输入框/可编辑区域中时不抢占 Ctrl+F（例如添加供应商表单里
        // ProviderPresetSelector 的搜索框），避免与其同名快捷键冲突。
        if (isTextEditableTarget(document.activeElement)) return;
        event.preventDefault();
        setIsSearchOpen(true);
        return;
      }

      if (key === "escape") {
        setIsSearchOpen(false);
      }
    };

    globalThis.addEventListener("keydown", handleKeyDown);
    return () => globalThis.removeEventListener("keydown", handleKeyDown);
  }, []);

  useEffect(() => {
    if (isSearchOpen) {
      const frame = requestAnimationFrame(() => {
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      });
      return () => cancelAnimationFrame(frame);
    }
  }, [isSearchOpen]);

  // UX-07: also matches base URLs and model ids from the provider's config
  const filteredProviders = useMemo(() => {
    if (!searchTerm.trim()) return sortedProviders;
    return sortedProviders.filter((provider) =>
      matchesSearch(
        [
          provider.name,
          provider.notes,
          provider.websiteUrl,
          ...providerConfigSearchFields(provider.settingsConfig),
        ],
        searchTerm,
      ),
    );
  }, [searchTerm, sortedProviders]);
  // PERF-11: a new items array re-renders every useSortable consumer
  const sortableIds = useMemo(
    () => filteredProviders.map((provider) => provider.id),
    [filteredProviders],
  );

  const claudeDesktopStatusMessages = useMemo(() => {
    if (!traits.claudeDesktopBridge || !claudeDesktopStatus) return [];

    const messages: string[] = [];
    if (!claudeDesktopStatus.supported) {
      messages.push(t("claudeDesktop.statusUnsupported"));
      return messages;
    }

    if (claudeDesktopStatus.staleRawModels) {
      messages.push(t("claudeDesktop.statusStaleRawModels"));
    }
    if (claudeDesktopStatus.missingRouteMappings) {
      messages.push(t("claudeDesktop.statusMissingRouteMappings"));
    }
    if (
      claudeDesktopStatus.mode === "proxy" &&
      !claudeDesktopStatus.gatewayTokenConfigured
    ) {
      messages.push(t("claudeDesktop.statusGatewayTokenMissing"));
    }

    const expected = claudeDesktopStatus.expectedBaseUrl?.replace(/\/+$/, "");
    const actual = claudeDesktopStatus.actualBaseUrl?.replace(/\/+$/, "");
    if (expected && actual && expected !== actual) {
      messages.push(
        t("claudeDesktop.statusBaseUrlMismatch", {
          expected,
          actual,
        }),
      );
    }

    return messages;
  }, [traits.claudeDesktopBridge, claudeDesktopStatus, t]);

  if (isLoading) {
    return (
      <div className="space-y-3">
        {[0, 1, 2].map((index) => (
          <div
            key={index}
            className="w-full border border-dashed rounded-lg h-28 border-muted-foreground/40 bg-muted/40"
          />
        ))}
      </div>
    );
  }

  if (sortedProviders.length === 0) {
    return (
      <ProviderEmptyState
        appId={appId}
        onCreate={onCreate}
        onImport={() => importMutation.mutate()}
      />
    );
  }

  const renderProviderList = () => (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCenter}
      onDragEnd={handleDragEnd}
    >
      <SortableContext
        items={sortableIds}
        strategy={verticalListSortingStrategy}
      >
        <div className="space-y-3">
          {filteredProviders.map((provider) => {
            const isOmo = provider.category === "omo";
            const isOmoSlim = provider.category === "omo-slim";
            const isOmoCurrent = isOmo && provider.id === (currentOmoId || "");
            const isOmoSlimCurrent =
              isOmoSlim && provider.id === (currentOmoSlimId || "");
            const isHermesCurrent =
              usesModelProvider && hermesCurrentProviderId === provider.id;
            return (
              <SortableProviderCard
                key={provider.id}
                provider={provider}
                isCurrent={
                  isOmo
                    ? isOmoCurrent
                    : isOmoSlim
                      ? isOmoSlimCurrent
                      : usesModelProvider
                        ? isHermesCurrent
                        : provider.id === currentProviderId
                }
                appId={appId}
                isInConfig={isProviderInConfig(provider.id)}
                isOmo={isOmo}
                isOmoSlim={isOmoSlim}
                onSwitch={stableOnSwitch}
                onEdit={stableOnEdit}
                onDelete={stableOnDelete}
                onRemoveFromConfig={stableOnRemoveFromConfig}
                onDisableOmo={stableOnDisableOmo}
                onDisableOmoSlim={stableOnDisableOmoSlim}
                onDuplicate={stableOnDuplicate}
                onConfigureUsage={stableOnConfigureUsage}
                onOpenWebsite={stableOnOpenWebsite}
                onOpenTerminal={stableOnOpenTerminal}
                onTest={stableOnTest}
                isTesting={isChecking(provider.id)}
                isProxyRunning={isProxyRunning}
                isProxyTakeover={isProxyTakeover}
                isAutoFailoverEnabled={isFailoverModeActive}
                failoverPriority={getFailoverPriority(provider.id)}
                isInFailoverQueue={isInFailoverQueue(provider.id)}
                onToggleFailover={stableOnToggleFailover}
                activeProviderId={activeProviderId}
                health={healthById?.[provider.id]}
                // OpenClaw: default model / Hermes: model.provider === provider.id
                isDefaultModel={
                  usesModelProvider
                    ? isHermesCurrent
                    : isProviderDefaultModel(provider.id)
                }
                onSetAsDefault={stableOnSetAsDefault}
              />
            );
          })}
        </div>
      </SortableContext>
    </DndContext>
  );

  return (
    <div className="mt-4 space-y-4">
      {claudeDesktopStatusMessages.length > 0 && (
        <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-sm text-amber-900 dark:text-amber-200">
          <div className="flex items-center gap-2 font-medium">
            <AlertTriangle className="h-4 w-4 shrink-0" />
            {t("claudeDesktop.statusTitle")}
          </div>
          <ul className="mt-2 space-y-1 text-xs leading-relaxed">
            {claudeDesktopStatusMessages.map((message) => (
              <li key={message}>{message}</li>
            ))}
          </ul>
        </div>
      )}
      {!isSearchOpen && (
        <div className="flex justify-end -mb-2">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-7 gap-1 text-xs text-muted-foreground"
            onClick={() => setIsSearchOpen(true)}
            aria-keyshortcuts="Control+F Meta+F"
          >
            <Search className="h-3.5 w-3.5" />
            {t("provider.searchAriaLabel")}
          </Button>
        </div>
      )}
      <AnimatePresence>
        {isSearchOpen && (
          <motion.div
            key="provider-search"
            initial={{ opacity: 0, y: -8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -8, scale: 0.98 }}
            transition={{ duration: 0.18, ease: "easeOut" }}
            className="fixed left-1/2 top-[6.5rem] z-40 w-[min(90vw,26rem)] -translate-x-1/2 sm:right-6 sm:left-auto sm:translate-x-0"
          >
            <div className="p-4 space-y-3 border shadow-md rounded-2xl border-white/10 bg-background/95 shadow-black/20 backdrop-blur-md">
              <div className="relative flex items-center gap-2">
                <Search className="absolute w-4 h-4 -translate-y-1/2 pointer-events-none left-3 top-1/2 text-muted-foreground" />
                <Input
                  ref={searchInputRef}
                  value={searchTerm}
                  onChange={(event) => setSearchTerm(event.target.value)}
                  placeholder={t("provider.searchPlaceholder")}
                  aria-label={t("provider.searchAriaLabel")}
                  className="pr-16 pl-9"
                />
                {searchTerm && (
                  <Button
                    variant="ghost"
                    size="sm"
                    className="absolute text-xs -translate-y-1/2 right-11 top-1/2"
                    onClick={() => setSearchTerm("")}
                  >
                    {t("common.clear")}
                  </Button>
                )}
                <Button
                  variant="ghost"
                  size="icon"
                  className="ml-auto"
                  onClick={() => setIsSearchOpen(false)}
                  aria-label={t("provider.searchCloseAriaLabel")}
                >
                  <X className="w-4 h-4" />
                </Button>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-muted-foreground">
                <span>{t("provider.searchScopeHint")}</span>
                <span>{t("provider.searchCloseHint")}</span>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {filteredProviders.length === 0 ? (
        <div className="px-6 py-8 text-sm text-center border border-dashed rounded-lg border-border text-muted-foreground">
          {t("provider.noSearchResults")}
        </div>
      ) : (
        renderProviderList()
      )}
    </div>
  );
}

interface SortableProviderCardProps {
  provider: Provider;
  isCurrent: boolean;
  appId: AppId;
  isInConfig: boolean;
  isOmo: boolean;
  isOmoSlim: boolean;
  onSwitch: (provider: Provider) => void;
  onEdit: (provider: Provider) => void;
  onDelete: (provider: Provider) => void;
  onRemoveFromConfig?: (provider: Provider) => void;
  onDisableOmo?: () => void;
  onDisableOmoSlim?: () => void;
  onDuplicate: (provider: Provider) => void;
  onConfigureUsage?: (provider: Provider) => void;
  onOpenWebsite: (url: string) => void;
  onOpenTerminal?: (provider: Provider) => void;
  onTest?: (provider: Provider) => void;
  isTesting: boolean;
  isProxyRunning: boolean;
  isProxyTakeover: boolean;
  isAutoFailoverEnabled: boolean;
  failoverPriority?: number;
  isInFailoverQueue: boolean;
  onToggleFailover: (providerId: string, enabled: boolean) => void;
  activeProviderId?: string;
  health?: ProviderHealth;
  // OpenClaw: default model
  isDefaultModel?: boolean;
  onSetAsDefault?: (provider: Provider) => void;
}

/** PERF-11: memoized; per-card closures are built here, not in the list. */
const SortableProviderCard = memo(function SortableProviderCard({
  provider,
  isCurrent,
  appId,
  isInConfig,
  isOmo,
  isOmoSlim,
  onSwitch,
  onEdit,
  onDelete,
  onRemoveFromConfig,
  onDisableOmo,
  onDisableOmoSlim,
  onDuplicate,
  onConfigureUsage,
  onOpenWebsite,
  onOpenTerminal,
  onTest,
  isTesting,
  isProxyRunning,
  isProxyTakeover,
  isAutoFailoverEnabled,
  failoverPriority,
  isInFailoverQueue,
  onToggleFailover,
  activeProviderId,
  health,
  isDefaultModel,
  onSetAsDefault,
}: SortableProviderCardProps) {
  const handleToggleFailover = useCallback(
    (enabled: boolean) => onToggleFailover(provider.id, enabled),
    [onToggleFailover, provider.id],
  );
  const handleSetAsDefault = useMemo(
    () => (onSetAsDefault ? () => onSetAsDefault(provider) : undefined),
    [onSetAsDefault, provider],
  );
  const handleConfigureUsage = useMemo(
    () => onConfigureUsage ?? (() => undefined),
    [onConfigureUsage],
  );
  const {
    setNodeRef,
    attributes,
    listeners,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: provider.id });

  const style: CSSProperties = {
    transform: CSS.Transform.toString(transform),
    transition,
  };

  return (
    <div ref={setNodeRef} style={style}>
      <ProviderCard
        provider={provider}
        isCurrent={isCurrent}
        appId={appId}
        isInConfig={isInConfig}
        isOmo={isOmo}
        isOmoSlim={isOmoSlim}
        onSwitch={onSwitch}
        onEdit={onEdit}
        onDelete={onDelete}
        onRemoveFromConfig={onRemoveFromConfig}
        onDisableOmo={onDisableOmo}
        onDisableOmoSlim={onDisableOmoSlim}
        onDuplicate={onDuplicate}
        onConfigureUsage={handleConfigureUsage}
        onOpenWebsite={onOpenWebsite}
        onOpenTerminal={onOpenTerminal}
        onTest={onTest}
        isTesting={isTesting}
        isProxyRunning={isProxyRunning}
        isProxyTakeover={isProxyTakeover}
        dragHandleProps={{
          attributes,
          listeners,
          isDragging,
        }}
        isAutoFailoverEnabled={isAutoFailoverEnabled}
        failoverPriority={failoverPriority}
        isInFailoverQueue={isInFailoverQueue}
        onToggleFailover={handleToggleFailover}
        activeProviderId={activeProviderId}
        health={health}
        // OpenClaw: default model
        isDefaultModel={isDefaultModel}
        onSetAsDefault={handleSetAsDefault}
      />
    </div>
  );
});

/** A callback with a stable identity that always calls the latest `fn`. */
function useStableCallback<A extends unknown[], R>(
  fn: (...args: A) => R,
): (...args: A) => R {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args: A) => ref.current(...args), []);
}

/** `useStableCallback` that stays undefined while `fn` is undefined. */
function useOptionalStableCallback<A extends unknown[], R>(
  fn: ((...args: A) => R) | undefined,
): ((...args: A) => R) | undefined {
  const stable = useStableCallback((...args: A) => fn?.(...args) as R);
  return fn ? stable : undefined;
}
