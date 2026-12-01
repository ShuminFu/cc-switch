import { AnimatePresence, m } from "framer-motion";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { APP_REGISTRY } from "@/config/appRegistry";
import { ProviderList } from "@/components/providers/ProviderList";

export interface ProviderListViewProps {
  activeApp: AppId;
  providers: Record<string, Provider>;
  currentProviderId: string;
  isLoading: boolean;
  isProxyRunning: boolean;
  isProxyTakeover: boolean;
  activeProviderId?: string;
  onSwitch: (provider: Provider) => void;
  onEdit: (provider: Provider) => void;
  onConfirm: (provider: Provider, action: "remove" | "delete") => void;
  onDisableOmo: () => void;
  onDisableOmoSlim: () => void;
  onDuplicate: (provider: Provider) => void;
  onConfigureUsage: (provider: Provider) => void;
  onOpenWebsite: (url: string) => void;
  onOpenTerminal: (provider: Provider) => void;
  onCreate: () => void;
  onSetAsDefaultModel: (provider: Provider) => void;
  onAddToBundle?: () => void;
}

/**
 * The providers view: the active app's list, with the per-app actions
 * enabled from the app registry's capabilities (CCS-1210).
 */
export function ProviderListView({
  activeApp,
  onConfirm,
  onDisableOmo,
  onDisableOmoSlim,
  onOpenTerminal,
  onSetAsDefaultModel,
  onSwitch,
  ...rest
}: ProviderListViewProps) {
  const caps = APP_REGISTRY[activeApp].capabilities;
  return (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
      <div className="flex-1 overflow-y-auto overflow-x-hidden pb-12 px-1">
        <AnimatePresence mode="wait">
          <m.div
            key={activeApp}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.15 }}
            className="space-y-4 compact:space-y-2"
          >
            <ProviderList
              {...rest}
              appId={activeApp}
              onSwitch={onSwitch}
              onDelete={(provider) => onConfirm(provider, "delete")}
              onRemoveFromConfig={
                caps.removeFromConfig
                  ? (provider) => onConfirm(provider, "remove")
                  : undefined
              }
              onDisableOmo={caps.omo ? onDisableOmo : undefined}
              onDisableOmoSlim={caps.omo ? onDisableOmoSlim : undefined}
              onOpenTerminal={caps.terminal ? onOpenTerminal : undefined}
              onSetAsDefault={
                caps.setAsDefault === "model"
                  ? onSetAsDefaultModel
                  : caps.setAsDefault === "switch"
                    ? onSwitch
                    : undefined
              }
            />
          </m.div>
        </AnimatePresence>
      </div>
    </div>
  );
}
