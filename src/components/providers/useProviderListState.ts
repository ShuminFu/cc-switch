import { useCallback, useEffect, useMemo, useRef } from "react";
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
import { isTextEditableTarget } from "@/utils/domUtils";
import { providerConfigSearchFields } from "@/lib/listSearch";
import { useListControls } from "@/hooks/useListControls";
import { getAppCapabilities } from "@/config/appCapabilities";
import { isHermesReadOnlyProvider } from "@/config/hermesProviderPresets";
import { queryKeys } from "@/lib/query/keys";
import { getAppTraits, type AppTraits } from "@/config/appTraits";
import { providerDeleteScope, usePendingDeletes } from "@/lib/undoableDelete";
import { useAppProvidersHealth } from "@/lib/query/failover";
import {
  useOptionalStableCallback,
  useStableCallback,
} from "@/hooks/useStableCallback";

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

export interface ProviderListProps {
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
  /** UX-07: soft-deletes several providers at once (one undo toast). */
  onBulkDelete?: (providers: Provider[]) => void;
}

const providerId = (provider: Provider) => provider.id;
/** UX-07: name, notes, website, base URLs and model ids. */
const providerSearchFields = (provider: Provider) => [
  provider.name,
  provider.notes,
  provider.websiteUrl,
  ...providerConfigSearchFields(provider.settingsConfig),
];

/** REF-26: state and handlers of `ProviderList`. */
export function useProviderListState({
  providers,
  currentProviderId,
  activeProviderId,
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
  isProxyRunning = false,
  isProxyTakeover = false,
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
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }
    };

    globalThis.addEventListener("keydown", handleKeyDown);
    return () => globalThis.removeEventListener("keydown", handleKeyDown);
  }, []);

  // UX-07: shared list toolbar — search (also base URLs and model ids from
  // the provider's config) and multi-select for bulk actions
  const list = useListControls(
    sortedProviders,
    providerId,
    providerSearchFields,
  );
  const filteredProviders = list.visible;
  // PERF-11: a new items array re-renders every useSortable consumer
  const sortableIds = useMemo(
    () => filteredProviders.map((provider) => provider.id),
    [filteredProviders],
  );

  /** The card's "current" marker, per the app's notion of active provider. */
  const isProviderCurrent = useCallback(
    (provider: Provider): boolean => {
      if (provider.category === "omo") return provider.id === currentOmoId;
      if (provider.category === "omo-slim") {
        return provider.id === currentOmoSlimId;
      }
      if (usesModelProvider) return provider.id === hermesCurrentProviderId;
      return provider.id === currentProviderId;
    },
    [
      currentOmoId,
      currentOmoSlimId,
      usesModelProvider,
      hermesCurrentProviderId,
      currentProviderId,
    ],
  );

  /**
   * UX-07: bulk delete never touches the provider in use — current, default
   * model, the one the proxy is routing to — nor read-only entries.
   */
  const isBulkDeletable = useCallback(
    (provider: Provider): boolean => {
      if (
        traits.readOnlyEntries === "hermesProvidersDict" &&
        isHermesReadOnlyProvider(provider.settingsConfig)
      ) {
        return false;
      }
      if (isProviderCurrent(provider)) return false;
      if (activeProviderId && provider.id === activeProviderId) return false;
      if (
        getAppCapabilities(appId).additiveMode &&
        isProviderDefaultModel(provider.id)
      ) {
        return false;
      }
      return true;
    },
    [
      traits.readOnlyEntries,
      isProviderCurrent,
      activeProviderId,
      appId,
      isProviderDefaultModel,
    ],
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

  return {
    isChecking,
    healthById,
    stableOnSwitch,
    stableOnEdit,
    stableOnDelete,
    stableOnDuplicate,
    stableOnOpenWebsite,
    stableOnRemoveFromConfig,
    stableOnDisableOmo,
    stableOnDisableOmoSlim,
    stableOnConfigureUsage,
    stableOnOpenTerminal,
    stableOnSetAsDefault,
    sortedProviders,
    sensors,
    handleDragEnd,
    usesModelProvider,
    hermesCurrentProviderId,
    isProviderInConfig,
    isProviderDefaultModel,
    isAutoFailoverEnabled,
    isFailoverModeActive,
    currentOmoId,
    currentOmoSlimId,
    getFailoverPriority,
    isInFailoverQueue,
    list,
    searchInputRef,
    isProviderCurrent,
    isBulkDeletable,
    addToQueue,
    removeFromQueue,
    stableOnToggleFailover,
    stableOnTest,
    importMutation,
    filteredProviders,
    sortableIds,
    claudeDesktopStatusMessages,
  };
}
