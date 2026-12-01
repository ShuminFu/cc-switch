import { DndContext, closestCenter } from "@dnd-kit/core";
import {
  SortableContext,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ProviderEmptyState } from "@/components/providers/ProviderEmptyState";
import { ListToolbar } from "@/components/common/ListToolbar";
import { SortableProviderCard } from "./SortableProviderCard";
import { ProviderBulkActions } from "./ProviderBulkActions";
import {
  ProviderListProps,
  useProviderListState,
} from "./useProviderListState";

export function ProviderList(props: ProviderListProps) {
  const {
    appId,
    onCreate,
    isLoading = false,
    isProxyRunning = false,
    isProxyTakeover = false,
    activeProviderId,
    onBulkDelete,
  } = props;
  const { t } = useTranslation();
  const {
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
    isFailoverModeActive,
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
  } = useProviderListState(props);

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
            const isHermesCurrent =
              usesModelProvider && hermesCurrentProviderId === provider.id;
            return (
              <SortableProviderCard
                key={provider.id}
                provider={provider}
                isCurrent={isProviderCurrent(provider)}
                isSelected={list.selection.isSelected(provider.id)}
                onToggleSelect={list.selection.toggle}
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
      <ListToolbar
        query={list.query}
        onQueryChange={list.setQuery}
        placeholder={t("provider.searchPlaceholder")}
        searchLabel={t("provider.searchAriaLabel")}
        inputRef={searchInputRef}
        keyShortcuts="Control+F Meta+F"
        selection={list.selection}
        bulkActions={
          <ProviderBulkActions
            selected={filteredProviders.filter((p) =>
              list.selection.isSelected(p.id),
            )}
            isBulkBusy={list.isBulkBusy}
            isBulkDeletable={isBulkDeletable}
            onBulkDelete={onBulkDelete}
            failover={
              isFailoverModeActive
                ? {
                    isInQueue: isInFailoverQueue,
                    run: (ids, enabled) =>
                      list.runBulk(ids, (providerId) =>
                        (enabled ? addToQueue : removeFromQueue).mutateAsync({
                          appType: appId,
                          providerId,
                        }),
                      ),
                  }
                : undefined
            }
            onDone={list.selection.clear}
          />
        }
      />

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
