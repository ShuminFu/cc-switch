import type { ComponentProps } from "react";
import { motion, AnimatePresence } from "framer-motion";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { ProviderList } from "@/components/providers/ProviderList";

type ProviderListProps = ComponentProps<typeof ProviderList>;

/** 仅部分应用支持的列表操作；由 `gateProviderListActions` 按应用决定是否传给列表 */
export interface AppSpecificActions {
  /** 累加模式应用（OpenCode / OpenClaw / Hermes）：仅从 live 配置移除 */
  onRemoveFromConfig: (provider: Provider) => void;
  /** OpenCode：停用 OMO / OMO Slim */
  onDisableOmo: () => void;
  onDisableOmoSlim: () => void;
  /** Claude：在所选目录打开终端 */
  onOpenTerminal: (provider: Provider) => void;
  /** OpenClaw：设为默认模型 */
  onSetDefaultModel: (provider: Provider) => void;
  /** Hermes 的"设为默认"就是切换 */
  onSwitch: (provider: Provider) => void;
}

/** 按应用筛选列表操作（纯函数，便于测试哪个应用暴露哪些操作） */
export function gateProviderListActions(
  appId: AppId,
  a: AppSpecificActions,
): Pick<
  ProviderListProps,
  | "onRemoveFromConfig"
  | "onDisableOmo"
  | "onDisableOmoSlim"
  | "onOpenTerminal"
  | "onSetAsDefault"
> {
  const additive =
    appId === "opencode" || appId === "openclaw" || appId === "hermes";
  return {
    onRemoveFromConfig: additive ? a.onRemoveFromConfig : undefined,
    onDisableOmo: appId === "opencode" ? a.onDisableOmo : undefined,
    onDisableOmoSlim: appId === "opencode" ? a.onDisableOmoSlim : undefined,
    onOpenTerminal: appId === "claude" ? a.onOpenTerminal : undefined,
    onSetAsDefault:
      appId === "openclaw"
        ? a.onSetDefaultModel
        : appId === "hermes"
          ? a.onSwitch
          : undefined,
  };
}

type ProvidersViewProps = Omit<
  ProviderListProps,
  | "appId"
  | "onRemoveFromConfig"
  | "onDisableOmo"
  | "onDisableOmoSlim"
  | "onOpenTerminal"
  | "onSetAsDefault"
> &
  Omit<AppSpecificActions, "onSwitch"> & { appId: AppId };

/** 供应商列表主视图（REF-20：自 App.tsx 拆出），切换应用时淡入 */
export function ProvidersView({
  appId,
  onRemoveFromConfig,
  onDisableOmo,
  onDisableOmoSlim,
  onOpenTerminal,
  onSetDefaultModel,
  ...listProps
}: ProvidersViewProps) {
  const gated = gateProviderListActions(appId, {
    onRemoveFromConfig,
    onDisableOmo,
    onDisableOmoSlim,
    onOpenTerminal,
    onSetDefaultModel,
    onSwitch: listProps.onSwitch,
  });
  return (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
      <div className="flex-1 overflow-y-auto overflow-x-hidden pb-12 px-1">
        <AnimatePresence mode="wait">
          <motion.div
            key={appId}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.15 }}
            className="space-y-4"
          >
            <ProviderList appId={appId} {...listProps} {...gated} />
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}
