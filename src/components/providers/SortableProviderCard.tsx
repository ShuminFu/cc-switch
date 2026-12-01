import { CSS } from "@dnd-kit/utilities";
import { useSortable } from "@dnd-kit/sortable";
import { memo, useCallback, useMemo, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { Checkbox } from "@/components/ui/checkbox";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { ProviderCard } from "@/components/providers/ProviderCard";
import type { ProviderHealth } from "@/types/proxy";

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
  /** UX-07: row selection for bulk actions. */
  isSelected?: boolean;
  onToggleSelect?: (providerId: string) => void;
}

/** PERF-11: memoized; per-card closures are built here, not in the list. */
export const SortableProviderCard = memo(function SortableProviderCard({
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
  isSelected = false,
  onToggleSelect,
}: SortableProviderCardProps) {
  const { t } = useTranslation();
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
    <div ref={setNodeRef} style={style} className="flex items-center gap-3">
      {onToggleSelect && (
        <Checkbox
          aria-label={t("list.selectItem", { name: provider.name })}
          checked={isSelected}
          onCheckedChange={() => onToggleSelect(provider.id)}
        />
      )}
      <div className="flex-1 min-w-0">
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
    </div>
  );
});
