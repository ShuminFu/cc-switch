import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import { AppSwitcher } from "@/components/AppSwitcher";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { ProxyToggle } from "@/components/proxy/ProxyToggle";
import { ClaudeDesktopRouteToggle } from "@/components/proxy/ClaudeDesktopRouteToggle";
import { FailoverToggle } from "@/components/proxy/FailoverToggle";
import { Button } from "@/components/ui/button";
import {
  isPerProviderRoutingApp,
  isProxyTakeoverApp,
} from "@/config/appConfig";
import type { View } from "./views";
import { AppNavButtons } from "./AppNavButtons";

const ADD_BUTTON_CLASS =
  "bg-orange-500 hover:bg-orange-600 dark:bg-orange-500 dark:hover:bg-orange-600 text-white shadow-lg shadow-orange-500/30 dark:shadow-orange-500/40 rounded-full w-8 h-8";

/**
 * 供应商视图顶栏的代理 / 故障转移开关与项目切换器（REF-20：自 App.tsx 拆出）。
 * Claude Desktop 显示路由开关而非代理开关，且没有故障转移。
 */
export function ProxyProfileControls({
  activeApp,
  enableLocalProxy,
  enableFailoverToggle,
  showProfileSwitcher,
}: {
  activeApp: AppId;
  enableLocalProxy: boolean;
  enableFailoverToggle: boolean;
  showProfileSwitcher: boolean;
}) {
  const isDesktop = activeApp === "claude-desktop";
  return (
    <>
      {(isProxyTakeoverApp(activeApp) || isDesktop) && (
        <div
          className="flex shrink-0 items-center gap-1.5"
          style={{ WebkitAppRegion: "no-drag" }}
        >
          {isDesktop ? (
            <ClaudeDesktopRouteToggle />
          ) : (
            enableLocalProxy && <ProxyToggle activeApp={activeApp} />
          )}
          {!isDesktop &&
            enableFailoverToggle &&
            !isPerProviderRoutingApp(activeApp) && (
              <FailoverToggle activeApp={activeApp} />
            )}
        </div>
      )}
      {showProfileSwitcher && (
        <div
          className="flex shrink-0 items-center"
          style={{ WebkitAppRegion: "no-drag" }}
        >
          <ProfileSwitcher activeApp={activeApp} />
        </div>
      )}
    </>
  );
}

/** 供应商视图顶栏右侧：应用切换、应用工具按钮与新增按钮 */
export function ProviderToolbar({
  activeApp,
  visibleApps,
  compact,
  hasSkillsSupport,
  hasSessionSupport,
  onSwitchApp,
  onNavigate,
  onOpenHermesWebUI,
  onAdd,
}: {
  activeApp: AppId;
  visibleApps: VisibleApps;
  compact: boolean;
  hasSkillsSupport: boolean;
  hasSessionSupport: boolean;
  onSwitchApp: (app: AppId) => void;
  onNavigate: (view: View) => void;
  onOpenHermesWebUI: () => void;
  onAdd: () => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <AppSwitcher
        activeApp={activeApp}
        onSwitch={onSwitchApp}
        visibleApps={visibleApps}
        compact={compact}
      />
      <AppNavButtons
        activeApp={activeApp}
        hasSkillsSupport={hasSkillsSupport}
        hasSessionSupport={hasSessionSupport}
        onNavigate={onNavigate}
        onOpenHermesWebUI={onOpenHermesWebUI}
      />
      <Button
        aria-label={t("a11y.add")}
        onClick={onAdd}
        size="icon"
        className={`ml-2 ${ADD_BUTTON_CLASS}`}
      >
        <Plus className="w-5 h-5" />
      </Button>
    </>
  );
}
