import { lazy, Suspense, useState } from "react";
import {
  Server,
  Activity,
  Zap,
  Globe,
  ShieldAlert,
  Radar,
  SearchCode,
  BarChart3,
  KeyRound,
} from "lucide-react";
import { m } from "framer-motion";
import { useTranslation } from "react-i18next";
import { Accordion } from "@/components/ui/accordion";
import { SettingsAccordionSection } from "@/components/settings/SettingsAccordionSection";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Badge } from "@/components/ui/badge";
import { ProxyPanel } from "@/components/proxy";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import { FailoverQueueManager } from "@/components/proxy/FailoverQueueManager";
import { RequestInspector } from "@/components/proxy/RequestInspector";
import { RectifierConfigPanel } from "@/components/settings/RectifierConfigPanel";
import { GlobalProxySettings } from "@/components/settings/GlobalProxySettings";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { ToggleRow } from "@/components/ui/toggle-row";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import type { SettingsFormState } from "@/hooks/useSettings";
import { logError } from "@/lib/log";
import { withFeatureLocale } from "@/i18n/featureLocales";

// Observability (metrics / tracing, CCS-707/708) and inbound API keys
// (CCS-711) load on demand, with their copy (feature locale "proxyAccess").
const ObservabilitySettings = lazy(
  withFeatureLocale(
    "proxyAccess",
    () => import("@/components/settings/ObservabilitySettings"),
  ),
);
const InboundKeysPanel = lazy(
  withFeatureLocale(
    "proxyAccess",
    () => import("@/components/proxy/InboundKeysPanel"),
  ),
);
// Routing policy UI (CCS-701…714) and its copy (feature locale) are their own
// chunks, loaded on first use.
const RoutingPanel = lazy(() =>
  import("@/i18n/featureLocales").then(({ withFeatureLocale }) =>
    withFeatureLocale(
      "routing",
      () => import("@/components/proxy/routing/RoutingPanel"),
    )(),
  ),
);

interface ProxyTabContentProps {
  settings: SettingsFormState;
  onAutoSave: (updates: Partial<SettingsFormState>) => Promise<boolean | void>;
  /** Controlled open accordion items (settings search, CCS-736). */
  openSections?: string[];
  onOpenSectionsChange?: (sections: string[]) => void;
}

export function ProxyTabContent({
  settings,
  onAutoSave,
  openSections,
  onOpenSectionsChange,
}: ProxyTabContentProps) {
  const { t } = useTranslation();
  const [showProxyConfirm, setShowProxyConfirm] = useState(false);
  const [showFailoverConfirm, setShowFailoverConfirm] = useState(false);

  const {
    isRunning,
    takeoverStatus,
    startProxyServer,
    stopWithRestore,
    isPending: isProxyPending,
  } = useProxyStatus();

  const handleToggleProxy = async (checked: boolean) => {
    try {
      if (!checked) {
        await stopWithRestore();
      } else if (!settings?.proxyConfirmed) {
        setShowProxyConfirm(true);
      } else {
        await startProxyServer();
      }
    } catch (error) {
      logError("Toggle proxy failed:", error);
    }
  };

  const handleProxyConfirm = async () => {
    setShowProxyConfirm(false);
    try {
      await onAutoSave({ proxyConfirmed: true });
      await startProxyServer();
    } catch (error) {
      logError("Proxy confirm failed:", error);
    }
  };

  const handleFailoverToggleChange = (checked: boolean) => {
    if (checked && !settings?.failoverConfirmed) {
      setShowFailoverConfirm(true);
    } else {
      void onAutoSave({ enableFailoverToggle: checked });
    }
  };

  const handleFailoverConfirm = async () => {
    setShowFailoverConfirm(false);
    try {
      await onAutoSave({ failoverConfirmed: true, enableFailoverToggle: true });
    } catch (error) {
      logError("Failover confirm failed:", error);
    }
  };

  return (
    <m.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.3 }}
      className="space-y-4"
    >
      <Accordion
        type="multiple"
        {...(openSections
          ? { value: openSections, onValueChange: onOpenSectionsChange }
          : { defaultValue: [] })}
        className="w-full space-y-4"
      >
        <SettingsAccordionSection
          value="proxy"
          icon={Server}
          iconClass="text-green-500"
          title={t("settings.advanced.proxy.title")}
          description={t("settings.advanced.proxy.description")}
          badge={
            <Badge
              variant={isRunning ? "default" : "secondary"}
              className="gap-1.5 h-6 ml-auto mr-2"
            >
              <Activity
                className={`h-3 w-3 ${isRunning ? "animate-pulse" : ""}`}
              />
              {isRunning
                ? t("settings.advanced.proxy.running")
                : t("settings.advanced.proxy.stopped")}
            </Badge>
          }
        >
          <ProxyPanel
            enableLocalProxy={settings?.enableLocalProxy ?? false}
            onEnableLocalProxyChange={(checked) =>
              onAutoSave({ enableLocalProxy: checked })
            }
            onToggleProxy={handleToggleProxy}
            isProxyPending={isProxyPending}
          />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="failover"
          icon={Activity}
          iconClass="text-orange-500"
          title={t("settings.advanced.failover.title")}
          description={t("settings.advanced.failover.description")}
        >
          <div className="space-y-6">
            <ToggleRow
              icon={<ShieldAlert className="h-4 w-4 text-orange-500" />}
              anchor="enableFailoverToggle"
              title={t("settings.advanced.proxy.enableFailoverToggle")}
              description={t(
                "settings.advanced.proxy.enableFailoverToggleDescription",
              )}
              checked={settings?.enableFailoverToggle ?? false}
              onCheckedChange={handleFailoverToggleChange}
            />

            <ToggleRow
              icon={<Radar className="h-4 w-4 text-orange-500" />}
              anchor="activeHealthProbe"
              title={t("settings.advanced.proxy.activeHealthProbe")}
              description={t(
                "settings.advanced.proxy.activeHealthProbeDescription",
              )}
              checked={settings?.proxyActiveHealthProbe ?? false}
              onCheckedChange={(checked) =>
                void onAutoSave({ proxyActiveHealthProbe: checked })
              }
            />

            {!isRunning && (
              <div className="p-4 rounded-lg bg-yellow-500/10 border border-yellow-500/20">
                <p className="text-sm text-yellow-600 dark:text-yellow-400">
                  {t("proxy.failover.proxyRequired")}
                </p>
              </div>
            )}

            <Tabs defaultValue="claude" className="w-full">
              <TabsList className="grid w-full grid-cols-3">
                <TabsTrigger value="claude">Claude</TabsTrigger>
                <TabsTrigger value="codex">Codex</TabsTrigger>
                <TabsTrigger value="gemini">Gemini</TabsTrigger>
              </TabsList>
              {(["claude", "codex", "gemini"] as const).map((appType) => {
                const failoverDisabled =
                  !isRunning || !(takeoverStatus?.[appType] ?? false);
                return (
                  <TabsContent
                    key={appType}
                    value={appType}
                    className="mt-4 space-y-6"
                  >
                    <div className="space-y-4">
                      <div>
                        <h4 className="text-sm font-semibold">
                          {t("proxy.failoverQueue.title")}
                        </h4>
                        <p className="text-xs text-muted-foreground">
                          {t("proxy.failoverQueue.description")}
                        </p>
                      </div>
                      <FailoverQueueManager
                        appType={appType}
                        disabled={failoverDisabled}
                      />
                    </div>
                    <div className="border-t border-border/50 pt-6">
                      <AutoFailoverConfigPanel
                        appType={appType}
                        disabled={failoverDisabled}
                      />
                    </div>
                    <div className="border-t border-border/50 pt-6">
                      <Suspense fallback={null}>
                        <RoutingPanel
                          appType={appType}
                          proxyRunning={isRunning}
                        />
                      </Suspense>
                    </div>
                  </TabsContent>
                );
              })}
            </Tabs>
          </div>
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="inspector"
          icon={SearchCode}
          iconClass="text-sky-500"
          title={t("proxy.inspector.title")}
          description={t("proxy.inspector.subtitle")}
        >
          <RequestInspector />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="inboundKeys"
          icon={KeyRound}
          iconClass="text-amber-500"
          title={t("proxy.inboundKeys.title")}
          description={t("proxy.inboundKeys.description")}
        >
          <Suspense fallback={null}>
            <InboundKeysPanel />
          </Suspense>
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="observability"
          icon={BarChart3}
          iconClass="text-indigo-500"
          title={t("proxy.observability.title")}
          description={t("proxy.observability.description")}
        >
          <Suspense fallback={null}>
            <ObservabilitySettings
              settings={settings}
              onAutoSave={onAutoSave}
            />
          </Suspense>
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="rectifier"
          icon={Zap}
          iconClass="text-purple-500"
          title={t("settings.advanced.rectifier.title")}
          description={t("settings.advanced.rectifier.description")}
        >
          <RectifierConfigPanel />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="globalProxy"
          icon={Globe}
          iconClass="text-cyan-500"
          title={t("settings.advanced.globalProxy.title")}
          description={t("settings.advanced.globalProxy.description")}
        >
          <GlobalProxySettings />
        </SettingsAccordionSection>
      </Accordion>

      <ConfirmDialog
        isOpen={showProxyConfirm}
        variant="info"
        title={t("confirm.proxy.title")}
        message={t("confirm.proxy.message")}
        confirmText={t("confirm.proxy.confirm")}
        onConfirm={() => void handleProxyConfirm()}
        onCancel={() => setShowProxyConfirm(false)}
      />

      <ConfirmDialog
        isOpen={showFailoverConfirm}
        variant="info"
        title={t("confirm.failover.title")}
        message={t("confirm.failover.message")}
        confirmText={t("confirm.failover.confirm")}
        onConfirm={() => void handleFailoverConfirm()}
        onCancel={() => setShowFailoverConfirm(false)}
      />
    </m.div>
  );
}
