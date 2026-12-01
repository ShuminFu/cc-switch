import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueries } from "@tanstack/react-query";
import {
  AppWindow,
  FolderOpen,
  Home,
  Keyboard,
  Play,
  Plus,
  Radio,
  Settings,
  Shuffle,
  Stethoscope,
} from "lucide-react";
import type { Provider, VisibleApps } from "@/types";
import type { AppId } from "@/lib/api";
import type { CurrentProfileIds } from "@/lib/api/profiles";
import {
  CommandPalette,
  type PaletteGroup,
  type PaletteItem,
} from "@/components/CommandPalette";
import { fetchProvidersData } from "@/lib/query/queries";
import { queryKeys } from "@/lib/query/keys";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useReachabilityCheck } from "@/hooks/useReachabilityCheck";
import {
  useAutoFailoverEnabled,
  useSetAutoFailoverEnabled,
} from "@/lib/query/failover";
import {
  useApplyProfileMutation,
  useProfilesQuery,
} from "@/lib/query/profiles";
import { APP_PROFILE_SCOPE } from "@/components/profiles/scope";
import {
  isPerProviderRoutingApp,
  isProxyTakeoverApp,
} from "@/config/appConfig";
import { APP_DISPLAY_ORDER, LAST_APP_STORAGE_KEY } from "./appState";
import { navButtonsFor } from "./AppNavButtons";
import type { SettingsTab } from "./HeaderTitle";
import type { View } from "./views";

const SETTINGS_TABS: ReadonlyArray<{ tab: SettingsTab; labelKey: string }> = [
  { tab: "general", labelKey: "settings.tabGeneral" },
  { tab: "proxy", labelKey: "settings.tabProxy" },
  { tab: "auth", labelKey: "settings.tabAuth" },
  { tab: "advanced", labelKey: "settings.tabAdvanced" },
  { tab: "usage", labelKey: "usage.title" },
  { tab: "about", labelKey: "common.about" },
];

export interface AppCommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  activeApp: AppId;
  visibleApps: VisibleApps;
  currentView: View;
  hasSkillsSupport: boolean;
  hasSessionSupport: boolean;
  /** 当前应用的供应商（来自 App 的查询） */
  providers: Record<string, Provider>;
  currentProviderId: string;
  /** 当前应用的完整切换流程（useProviderActions.switchProvider） */
  switchProvider: (provider: Provider) => void | Promise<void>;
  enableLocalProxy: boolean;
  enableFailoverToggle: boolean;
  onNavigate: (view: View) => void;
  onSwitchApp: (app: AppId) => void;
  onOpenSettings: (tab: SettingsTab) => void;
  onAddProvider: () => void;
  onOpenShortcuts: () => void;
  onOpenHermesWebUI: () => void;
}

/**
 * App 级命令面板（UX-F2）：跳转视图 / 应用 / 设置分区、切换任一应用的供应商、
 * 接管与故障转移开关、测试当前供应商、应用项目。全部复用已有的 hooks 与命令。
 *
 * 切换其他应用的供应商：先切到该应用，等 App 的供应商列表就绪后再走该应用
 * 完整的切换流程（同一套提示与代理热切换逻辑）。
 */
export function AppCommandPalette({
  open,
  onOpenChange,
  activeApp,
  visibleApps,
  currentView,
  hasSkillsSupport,
  hasSessionSupport,
  providers,
  currentProviderId,
  switchProvider,
  enableLocalProxy,
  enableFailoverToggle,
  onNavigate,
  onSwitchApp,
  onOpenSettings,
  onAddProvider,
  onOpenShortcuts,
  onOpenHermesWebUI,
}: AppCommandPaletteProps) {
  const { t } = useTranslation();
  const appLabel = (app: AppId) => t(`apps.${app}`);

  // 与 AppSwitcher 一致：记住上次查看的应用
  const switchApp = (app: AppId) => {
    try {
      localStorage.setItem(LAST_APP_STORAGE_KEY, app);
    } catch {
      // 存储不可用时忽略
    }
    onSwitchApp(app);
  };

  const apps = useMemo(
    () => APP_DISPLAY_ORDER.filter((app) => visibleApps[app]),
    [visibleApps],
  );

  // 只在面板打开时拉取各应用的供应商（与 App 共用同一个查询缓存）
  const providerQueries = useQueries({
    queries: apps.map((app) => ({
      queryKey: queryKeys.providers(app),
      queryFn: () => fetchProvidersData(app),
      enabled: open,
    })),
  });

  const [pendingSwitch, setPendingSwitch] = useState<{
    app: AppId;
    providerId: string;
  } | null>(null);
  useEffect(() => {
    if (!pendingSwitch || pendingSwitch.app !== activeApp) return;
    const provider = providers[pendingSwitch.providerId];
    if (!provider) return;
    setPendingSwitch(null);
    void switchProvider(provider);
  }, [pendingSwitch, activeApp, providers, switchProvider]);

  const { isRunning, takeoverStatus, setTakeoverForApp, startProxyServer } =
    useProxyStatus();
  const takeoverOn = takeoverStatus?.[activeApp] ?? false;
  const failoverCapable =
    isProxyTakeoverApp(activeApp) && !isPerProviderRoutingApp(activeApp);
  const { data: failoverOn = false } = useAutoFailoverEnabled(activeApp);
  const setFailover = useSetAutoFailoverEnabled();
  const { checkProvider } = useReachabilityCheck(activeApp);

  const scope = APP_PROFILE_SCOPE[activeApp];
  const { data: profilesData } = useProfilesQuery();
  const applyProfile = useApplyProfileMutation();

  const groups: PaletteGroup[] = [];

  // —— 导航 ——
  const navigation: PaletteItem[] = [];
  if (currentView !== "providers") {
    navigation.push({
      id: "nav:providers",
      label: t("commandPalette.goToProviders"),
      icon: <Home />,
      onSelect: () => onNavigate("providers"),
    });
  }
  for (const button of navButtonsFor(activeApp, {
    skills: hasSkillsSupport,
    sessions: hasSessionSupport,
  })) {
    if (button.visible === false) continue;
    const target = button.target;
    if ("view" in target && target.view === currentView) continue;
    navigation.push({
      id: `nav:${button.key}`,
      label: t(button.titleKey),
      hint: appLabel(activeApp),
      icon: button.icon,
      onSelect: () =>
        "view" in target ? onNavigate(target.view) : onOpenHermesWebUI(),
    });
  }
  for (const { tab, labelKey } of SETTINGS_TABS) {
    navigation.push({
      id: `settings:${tab}`,
      label: t("commandPalette.openSettingsTab", { tab: t(labelKey) }),
      icon: <Settings />,
      keywords: ["settings"],
      onSelect: () => onOpenSettings(tab),
    });
  }
  groups.push({
    id: "navigation",
    heading: t("commandPalette.groups.navigation"),
    items: navigation,
  });

  // —— 应用 ——
  groups.push({
    id: "apps",
    heading: t("commandPalette.groups.apps"),
    items: apps
      .filter((app) => app !== activeApp)
      .map((app) => ({
        id: `app:${app}`,
        label: t("commandPalette.switchApp", { app: appLabel(app) }),
        icon: <AppWindow />,
        onSelect: () => {
          switchApp(app);
          onNavigate("providers");
        },
      })),
  });

  // —— 动作（当前应用） ——
  const actions: PaletteItem[] = [];
  const currentProvider = providers[currentProviderId];
  if (currentProvider) {
    actions.push({
      id: "action:test-current",
      label: t("commandPalette.testCurrent", { name: currentProvider.name }),
      hint: appLabel(activeApp),
      icon: <Stethoscope />,
      onSelect: () =>
        void checkProvider(currentProvider.id, currentProvider.name),
    });
  }
  if (isProxyTakeoverApp(activeApp) && enableLocalProxy) {
    actions.push({
      id: "action:takeover",
      label: t(
        takeoverOn ? "commandPalette.takeoverOff" : "commandPalette.takeoverOn",
        { app: appLabel(activeApp) },
      ),
      icon: <Radio />,
      onSelect: () => {
        void setTakeoverForApp({
          appType: activeApp,
          enabled: !takeoverOn,
        }).catch(() => {
          // 错误提示由 mutation 处理
        });
      },
    });
    if (takeoverOn && !isRunning) {
      actions.push({
        id: "action:start-proxy",
        label: t("proxy.takeover.startProxy"),
        icon: <Play />,
        onSelect: () => {
          void startProxyServer().catch(() => {
            // 错误提示由 mutation 处理
          });
        },
      });
    }
  }
  if (failoverCapable && enableFailoverToggle && (takeoverOn || failoverOn)) {
    actions.push({
      id: "action:failover",
      label: t(
        failoverOn ? "commandPalette.failoverOff" : "commandPalette.failoverOn",
        { app: appLabel(activeApp) },
      ),
      icon: <Shuffle />,
      onSelect: () =>
        setFailover.mutate({ appType: activeApp, enabled: !failoverOn }),
    });
  }
  actions.push(
    {
      id: "action:add-provider",
      label: t("commandPalette.addProvider", { app: appLabel(activeApp) }),
      icon: <Plus />,
      onSelect: onAddProvider,
    },
    {
      id: "action:shortcuts",
      label: t("shortcuts.title"),
      icon: <Keyboard />,
      onSelect: onOpenShortcuts,
    },
  );
  groups.push({
    id: "actions",
    heading: t("commandPalette.groups.actions"),
    items: actions,
  });

  // —— 项目 ——
  if (scope && profilesData) {
    const currentKey = (
      scope === "claude-desktop" ? "claudeDesktop" : scope
    ) as keyof CurrentProfileIds;
    const currentProfileId = profilesData.currentIds?.[currentKey] ?? null;
    groups.push({
      id: "projects",
      heading: t("commandPalette.groups.projects"),
      items: profilesData.profiles
        .filter(
          (profile) => profile.id !== currentProfileId && !profile.corrupt,
        )
        .map((profile) => ({
          id: `project:${profile.id}`,
          label: t("commandPalette.applyProject", { name: profile.name }),
          hint: appLabel(activeApp),
          icon: <FolderOpen />,
          onSelect: () => applyProfile.mutate({ id: profile.id, scope }),
        })),
    });
  }

  // —— 供应商（全部可见应用） ——
  const providerItems: PaletteItem[] = [];
  apps.forEach((app, index) => {
    const data =
      app === activeApp
        ? { providers, currentProviderId }
        : providerQueries[index]?.data;
    if (!data) return;
    for (const provider of Object.values(data.providers)) {
      if (provider.id === data.currentProviderId) continue;
      providerItems.push({
        id: `provider:${app}:${provider.id}`,
        label: t("commandPalette.switchProvider", { name: provider.name }),
        hint: appLabel(app),
        keywords: [provider.notes ?? "", provider.websiteUrl ?? ""].filter(
          Boolean,
        ),
        onSelect: () => {
          if (app === activeApp) {
            void switchProvider(provider);
            return;
          }
          switchApp(app);
          onNavigate("providers");
          setPendingSwitch({ app, providerId: provider.id });
        },
      });
    }
  });
  groups.push({
    id: "providers",
    heading: t("commandPalette.groups.providers"),
    items: providerItems,
  });

  return (
    <CommandPalette open={open} onOpenChange={onOpenChange} groups={groups} />
  );
}
