import { AnimatePresence, motion } from "framer-motion";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { ProviderList } from "@/components/providers/ProviderList";
import {
  isAdditiveApp,
  type ProviderConfirmAction,
} from "@/hooks/useProviderPageActions";

interface ProvidersViewProps {
  activeApp: AppId;
  providers: Record<string, Provider>;
  currentProviderId: string;
  isLoading: boolean;
  isProxyRunning: boolean;
  isProxyTakeover: boolean;
  activeProviderId?: string;
  onSwitch: (provider: Provider) => Promise<unknown> | void;
  onEdit: (provider: Provider) => void;
  onConfirmAction: (action: ProviderConfirmAction) => void;
  onDisableOmo: () => void;
  onDisableOmoSlim: () => void;
  onDuplicate: (provider: Provider) => Promise<void>;
  onConfigureUsage: (provider: Provider) => void;
  onOpenWebsite: (url: string) => Promise<void>;
  onOpenTerminal: (provider: Provider) => Promise<void>;
  onCreate: () => void;
  onSetAsDefaultModel: (provider: Provider) => Promise<unknown> | void;
  /** UX-07: soft-delete several providers (one undo toast). */
  onBulkDelete?: (providers: Provider[]) => void;
}

/** REF-14: the provider list page, with per-app actions wired in. */
export function ProvidersView({
  activeApp,
  onSwitch,
  onConfirmAction,
  onDisableOmo,
  onDisableOmoSlim,
  onOpenTerminal,
  onSetAsDefaultModel,
  ...listProps
}: ProvidersViewProps) {
  return (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
      <div className="flex-1 overflow-y-auto overflow-x-hidden pb-12 px-1">
        <AnimatePresence mode="wait">
          <motion.div
            key={activeApp}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.15 }}
            className="space-y-4"
          >
            <ProviderList
              {...listProps}
              appId={activeApp}
              onSwitch={onSwitch}
              onDelete={(provider) =>
                onConfirmAction({ provider, action: "delete" })
              }
              onRemoveFromConfig={
                isAdditiveApp(activeApp)
                  ? (provider) =>
                      onConfirmAction({ provider, action: "remove" })
                  : undefined
              }
              onDisableOmo={activeApp === "opencode" ? onDisableOmo : undefined}
              onDisableOmoSlim={
                activeApp === "opencode" ? onDisableOmoSlim : undefined
              }
              onOpenTerminal={
                activeApp === "claude" ? onOpenTerminal : undefined
              }
              onSetAsDefault={
                activeApp === "openclaw"
                  ? onSetAsDefaultModel
                  : activeApp === "hermes"
                    ? onSwitch
                    : undefined
              }
            />
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}
