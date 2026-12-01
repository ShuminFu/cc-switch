import { DndContext, closestCenter } from "@dnd-kit/core";
import {
  SortableContext,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { AnimatePresence, motion } from "framer-motion";
import { AlertTriangle, Search, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ProviderEmptyState } from "@/components/providers/ProviderEmptyState";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { SortableProviderCard } from "./SortableProviderCard";
import {
  ProviderListProps,
  useProviderListState,
} from "./useProviderListState";

export function ProviderList(props: ProviderListProps) {
  const {
    currentProviderId,
    appId,
    onCreate,
    isLoading = false,
    isProxyRunning = false,
    isProxyTakeover = false,
    activeProviderId,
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
    currentOmoId,
    currentOmoSlimId,
    getFailoverPriority,
    isInFailoverQueue,
    searchTerm,
    setSearchTerm,
    isSearchOpen,
    setIsSearchOpen,
    searchInputRef,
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
