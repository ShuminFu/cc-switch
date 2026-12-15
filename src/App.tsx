import {
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import { ArrowLeft } from "lucide-react";
import { useSettingsQuery } from "@/lib/query";
import { appHas, getFirstVisibleApp, isAppVisible } from "@/config/apps";
import { useOpenClawHealth } from "@/hooks/useOpenClaw";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { cn } from "@/lib/utils";
import { useShortcut } from "@/lib/shortcuts";
import { ProviderCommandPalette } from "@/components/providers/ProviderCommandPalette";
import {
  isWindows,
  isLinux,
  DRAG_REGION_ATTR,
  DRAG_REGION_STYLE,
} from "@/lib/platform";
import { Button } from "@/components/ui/button";
import { HelpLink } from "@/components/common/HelpLink";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { DeepLinkActionHandler } from "@/components/deeplink-actions/DeepLinkActionHandler";
import { FirstRunWizard } from "@/components/onboarding";
import OpenClawHealthBanner from "@/components/openclaw/OpenClawHealthBanner";
import { ErrorBoundary } from "@/app/ErrorBoundary";
import { EnvConflictBanner } from "@/app/EnvConflictBanner";
import { ManagedPolicyBanner } from "@/components/policy/ManagedPolicyBanner";
import { StartupWarningsNotifier } from "@/components/notifications/StartupWarningsNotifier";
import { KeyboardShortcutsDialog } from "@/components/common/KeyboardShortcutsDialog";
import {
  NavigationProvider,
  VIEW_PARENT,
  useNavigation,
  type ViewId,
} from "@/app/navigation";
import {
  NO_DRAG_STYLE,
  PageHeaderSlotsProvider,
  type PageHeaderSlots,
} from "@/app/PageHeader";
import { ROUTES } from "@/app/routes";
import { TitleBar } from "@/app/TitleBar";
import { useAppEvents } from "@/app/useAppEvents";

const DEFAULT_DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px
const HEADER_HEIGHT = 64; // px

/**
 * Keyboard navigation through the shortcut registry (FE-ARCH-16):
 * Cmd/Ctrl+, opens settings, Escape goes to the parent page unless a dialog
 * or a text field has focus.
 */
function useShellShortcuts() {
  const { t } = useTranslation();
  const { view, navigate, goBack, navigationBlocked } = useNavigation();
  const viewRef = useRef<ViewId>(view);
  viewRef.current = view;
  // A page with in-flight management work blocks shell navigation (upstream #5967).
  const blockedRef = useRef(navigationBlocked);
  blockedRef.current = navigationBlocked;

  useShortcut(
    {
      id: "shell.settings",
      keys: "mod+,",
      label: t("palette.openSettings", { defaultValue: "Open settings" }),
      allowInInput: true,
    },
    () => {
      if (blockedRef.current) return;
      navigate("settings");
    },
  );

  useShortcut(
    {
      id: "shell.back",
      keys: "escape",
      label: t("palette.goBack", { defaultValue: "Back to the previous page" }),
    },
    () => {
      if (document.body.style.overflow === "hidden") return false;
      if (VIEW_PARENT[viewRef.current] === null) return false;
      if (blockedRef.current) return false;
      goBack();
    },
  );
}

/**
 * App shell: title bar, header chrome with page-owned slots, and the current
 * page. Navigation state lives in `NavigationProvider`, pages in
 * `src/routes/` and the route table in `src/app/routes.tsx`.
 */
function AppShell() {
  const { t } = useTranslation();
  const {
    view,
    activeApp,
    featureApp,
    goBack,
    navigate,
    setActiveApp,
    navigationBlocked,
  } = useNavigation();
  const route = ROUTES[view];
  const Page = route.Component;
  const isRootPage = VIEW_PARENT[view] === null;

  const { data: settingsData } = useSettingsQuery();
  const useAppWindowControls =
    isLinux() && (settingsData?.useAppWindowControls ?? false);
  const dragBarHeight = useAppWindowControls ? 32 : DEFAULT_DRAG_BAR_HEIGHT;
  const contentTopOffset = dragBarHeight + HEADER_HEIGHT;
  const visibleApps = settingsData?.visibleApps;

  useEffect(() => {
    if (!isAppVisible(visibleApps, activeApp)) {
      setActiveApp(getFirstVisibleApp(visibleApps));
    }
  }, [visibleApps, activeApp, setActiveApp]);

  // Leave shared-feature pages the newly selected app does not support
  // (e.g. Pi has no MCP registry, upstream #6064).
  useEffect(() => {
    if (
      (view === "mcp" && !appHas(featureApp, "mcp")) ||
      (view === "sessions" && !appHas(featureApp, "sessions"))
    ) {
      navigate("providers");
    }
  }, [view, featureApp, navigate]);

  useAppEvents();
  useUsageCacheBridge();
  useShellShortcuts();

  const paletteNavigation = useMemo(
    () => ({
      activeApp,
      setActiveApp,
      // In-flight management work blocks shell navigation (upstream #5967).
      openPage: (page: ViewId) => {
        if (!navigationBlocked) navigate(page);
      },
    }),
    [activeApp, setActiveApp, navigate, navigationBlocked],
  );

  const showHealthBanner =
    appHas(activeApp, "healthBanner") && route.appHealthBanner === true;
  const { data: healthWarnings = [] } = useOpenClawHealth(showHealthBanner);

  const [slots, setSlots] = useState<PageHeaderSlots>({
    start: null,
    actions: null,
  });
  // Stable ref callbacks: a new function each render would make React detach
  // and re-attach the ref, resetting the slots in a render loop.
  const setStartSlot = useCallback(
    (el: HTMLDivElement | null) =>
      setSlots((prev) => (prev.start === el ? prev : { ...prev, start: el })),
    [],
  );
  const setActionsSlot = useCallback(
    (el: HTMLDivElement | null) =>
      setSlots((prev) =>
        prev.actions === el ? prev : { ...prev, actions: el },
      ),
    [],
  );

  return (
    <div
      className="flex flex-col h-screen overflow-hidden bg-background text-foreground selection:bg-primary/30 pb-4"
      style={{ overflowX: "hidden", paddingTop: contentTopOffset }}
    >
      <TitleBar
        height={dragBarHeight}
        showWindowControls={useAppWindowControls}
        settingsLoaded={Boolean(settingsData)}
      />
      <EnvConflictBanner activeApp={activeApp} />
      <ManagedPolicyBanner />
      <StartupWarningsNotifier />
      <KeyboardShortcutsDialog />

      <PageHeaderSlotsProvider value={slots}>
        <header
          className="fixed z-50 w-full transition-all duration-300 bg-background/80 backdrop-blur-md"
          {...DRAG_REGION_ATTR}
          style={{
            ...DRAG_REGION_STYLE,
            top: dragBarHeight,
            height: HEADER_HEIGHT,
          }}
        >
          <div
            className="flex h-full items-center justify-between gap-2 px-6"
            {...DRAG_REGION_ATTR}
            style={{ ...DRAG_REGION_STYLE }}
          >
            <div className="flex items-center gap-1" style={NO_DRAG_STYLE}>
              {!isRootPage && (
                <div className="flex items-center gap-2">
                  <Button
                    variant="outline"
                    size="icon"
                    onClick={goBack}
                    disabled={navigationBlocked}
                    className={cn(
                      "mr-2 rounded-lg",
                      navigationBlocked && "disabled:opacity-100",
                    )}
                    aria-label={t("common.back", { defaultValue: "Back" })}
                  >
                    <ArrowLeft className="w-4 h-4" />
                  </Button>
                  <h1 className="text-lg font-semibold">
                    {route.title?.(t, { featureApp })}
                  </h1>
                  {route.help && <HelpLink topic={route.help} />}
                </div>
              )}
              {/* Filled by the root page via <PageHeaderStart>. */}
              <div ref={setStartSlot} className="contents" />
            </div>

            {/* Filled by the current page via <PageHeaderActions>. */}
            <div
              ref={setActionsSlot}
              className="flex flex-1 min-w-0 items-center justify-end gap-1.5"
            />
          </div>
        </header>

        <main className="flex-1 min-h-0 flex flex-col overflow-y-auto animate-fade-in">
          {showHealthBanner && healthWarnings.length > 0 && (
            <OpenClawHealthBanner warnings={healthWarnings} />
          )}
          <AnimatePresence mode="wait">
            <motion.div
              key={view}
              className="flex-1 min-h-0"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.2 }}
            >
              <ErrorBoundary resetKey={view} variant="page">
                <Suspense fallback={null}>
                  <Page />
                </Suspense>
              </ErrorBoundary>
            </motion.div>
          </AnimatePresence>
        </main>
      </PageHeaderSlotsProvider>

      <DeepLinkImportDialog />
      <DeepLinkActionHandler />
      <FirstRunWizard />
      <ProviderCommandPalette navigation={paletteNavigation} />
    </div>
  );
}

function App() {
  return (
    <NavigationProvider>
      <AppShell />
    </NavigationProvider>
  );
}

export default App;
