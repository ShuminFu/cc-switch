import {
  Activity,
  Clock,
  TrendingUp,
  Server,
  ListOrdered,
  Zap,
  Power,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import { Input } from "@/components/ui/input";
import { ToggleRow } from "@/components/ui/toggle-row";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { AnimatePresence, motion } from "framer-motion";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { ProxyAccessTokens } from "@/components/proxy/ProxyAccessTokens";
import { appLabel } from "@/config/appLabels";
import { AutoSaveStatus, FieldError } from "@/components/common/AutoSaveStatus";
import { StatCard, ProviderQueueGroup } from "./ProxyPanelParts";
import { TAKEOVER_APPS, useProxyPanelState } from "./useProxyPanelState";

interface ProxyPanelProps {
  enableLocalProxy: boolean;
  onEnableLocalProxyChange: (checked: boolean) => void;
  onToggleProxy: (checked: boolean) => Promise<void>;
  isProxyPending: boolean;
}

export function ProxyPanel({
  enableLocalProxy,
  onEnableLocalProxyChange,
  onToggleProxy,
  isProxyPending,
}: ProxyPanelProps) {
  const { t } = useTranslation();
  const {
    status,
    isRunning,
    takeoverStatus,
    setTakeoverForApp,
    globalConfig,
    updateGlobalConfig,
    listenAddress,
    setListenAddress,
    pendingExposedSave,
    listenPort,
    setListenPort,
    queues,
    hasAnyQueue,
    handleTakeoverChange,
    handleLoggingChange,
    addressError,
    portError,
    basicAutoSave,
    confirmExposedSave,
    cancelExposedSave,
    formatUptime,
    formatAddressForUrl,
  } = useProxyPanelState();
  const commitOnBlur = () => void basicAutoSave.commit();
  const commitOnEnter = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") void basicAutoSave.commit();
  };

  return (
    <>
      <section className="space-y-4">
        {/* [1] Enable proxy button on main page — always visible */}
        <ToggleRow
          icon={<Zap className="h-4 w-4 text-green-500" />}
          title={t("settings.advanced.proxy.enableFeature")}
          description={t("settings.advanced.proxy.enableFeatureDescription")}
          checked={enableLocalProxy}
          onCheckedChange={onEnableLocalProxyChange}
        />

        {/* [2] Proxy service toggle — always visible */}
        <div className="flex items-center justify-between rounded-xl border border-border bg-card/50 p-4 transition-colors hover:bg-muted/50">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-background ring-1 ring-border">
              <Power className="h-4 w-4 text-green-500" />
            </div>
            <div className="space-y-1">
              <p className="text-sm font-medium leading-none">
                {t("proxyConfig.proxyEnabled")}
              </p>
              <p className="text-xs text-muted-foreground">
                {isRunning
                  ? t("settings.advanced.proxy.running")
                  : t("settings.advanced.proxy.stopped")}
              </p>
            </div>
          </div>
          <Switch
            aria-label={t("proxyConfig.proxyEnabled")}
            checked={isRunning}
            onCheckedChange={onToggleProxy}
            disabled={isProxyPending}
          />
        </div>

        {/* [3] App takeover switches — animated, visible only when proxy is running */}
        <AnimatePresence>
          {isRunning && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              transition={{ duration: 0.25, ease: "easeInOut" }}
              className="overflow-hidden"
            >
              <div className="rounded-xl border-2 border-primary/20 bg-primary/5 p-4 space-y-3">
                <p className="text-xs font-medium text-primary">
                  {t("proxyConfig.appTakeover")}
                </p>
                <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
                  {TAKEOVER_APPS.map((appType) => {
                    const isEnabled =
                      takeoverStatus?.[
                        appType as keyof typeof takeoverStatus
                      ] ?? false;
                    return (
                      <div
                        key={appType}
                        className="flex items-center justify-between rounded-md border border-primary/20 bg-background/60 px-3 py-2"
                      >
                        <span className="text-sm font-medium capitalize">
                          {appLabel(appType)}
                        </span>
                        <Switch
                          aria-label={appLabel(appType)}
                          checked={isEnabled}
                          onCheckedChange={(checked) =>
                            handleTakeoverChange(appType, checked)
                          }
                          disabled={setTakeoverForApp.isPending}
                        />
                      </div>
                    );
                  })}
                </div>
                <p className="text-xs text-muted-foreground">
                  {t("proxy.takeover.hint")}
                </p>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Running state: service info + stats */}
        {isRunning && status ? (
          <div className="space-y-6">
            {/* [4] Running info: address + current provider */}
            <div className="rounded-lg border border-border bg-muted/40 p-4 space-y-4">
              <div>
                <p className="text-xs text-muted-foreground mb-2">
                  {t("proxy.panel.serviceAddress")}
                </p>
                <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
                  <code className="flex-1 text-sm bg-background px-3 py-2 rounded-sm border border-border/60">
                    {formatAddressForUrl(status.address, status.port)}
                  </code>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => {
                      void navigator.clipboard.writeText(
                        formatAddressForUrl(status.address, status.port),
                      );
                      toast.success(t("proxy.panel.addressCopied"), {
                        closeButton: true,
                      });
                    }}
                  >
                    {t("common.copy")}
                  </Button>
                </div>
                <p className="text-xs text-muted-foreground mt-2">
                  {t("proxy.settings.restartRequired")}
                </p>
              </div>

              <div className="pt-3 border-t border-border space-y-2">
                <p className="text-xs text-muted-foreground">
                  {t("provider.inUse")}
                </p>
                {status.active_targets && status.active_targets.length > 0 ? (
                  <div className="grid gap-2 sm:grid-cols-2">
                    {status.active_targets.map((target) => (
                      <div
                        key={target.app_type}
                        className="flex items-center justify-between rounded-md border border-border bg-background/60 px-2 py-1.5 text-xs"
                      >
                        <span className="text-muted-foreground">
                          {target.app_type}
                        </span>
                        <span
                          className="ml-2 font-medium truncate text-foreground"
                          title={target.provider_name}
                        >
                          {target.provider_name}
                        </span>
                      </div>
                    ))}
                  </div>
                ) : status.current_provider ? (
                  <p className="text-sm text-muted-foreground">
                    {t("proxy.panel.currentProvider")}{" "}
                    <span className="font-medium text-foreground">
                      {status.current_provider}
                    </span>
                  </p>
                ) : (
                  <p className="text-sm text-yellow-600 dark:text-yellow-400">
                    {t("proxy.panel.waitingFirstRequest")}
                  </p>
                )}
              </div>

              {/* [5] Logging toggle */}
              <div className="pt-3 border-t border-border">
                <div className="flex items-center justify-between rounded-md border border-border bg-background/60 px-3 py-2">
                  <div className="space-y-0.5">
                    <Label className="text-sm font-medium">
                      {t("proxy.settings.fields.enableLogging.label")}
                    </Label>
                    <p className="text-xs text-muted-foreground">
                      {t("proxy.settings.fields.enableLogging.description")}
                    </p>
                  </div>
                  <Switch
                    aria-label={t("proxy.settings.fields.enableLogging.label")}
                    checked={globalConfig?.enableLogging ?? true}
                    onCheckedChange={handleLoggingChange}
                    disabled={updateGlobalConfig.isPending}
                  />
                </div>
              </div>

              {/* [6] Provider queues */}
              {hasAnyQueue && (
                <div className="pt-3 border-t border-border space-y-3">
                  <div className="flex items-center gap-2">
                    <ListOrdered className="h-3.5 w-3.5 text-muted-foreground" />
                    <p className="text-xs text-muted-foreground">
                      {t("proxy.failoverQueue.title")}
                    </p>
                  </div>

                  {queues.map(
                    ({ appType, items }) =>
                      items.length > 0 && (
                        <ProviderQueueGroup
                          key={appType}
                          appType={appType}
                          appLabel={appLabel(appType)}
                          targets={items.map((item) => ({
                            id: item.providerId,
                            name: item.providerName,
                          }))}
                          status={status}
                        />
                      ),
                  )}
                </div>
              )}
            </div>

            {/* [7] Stats cards */}
            <div className="grid gap-3 md:grid-cols-4">
              <StatCard
                icon={<Activity className="h-4 w-4" />}
                label={t("proxy.panel.stats.activeConnections")}
                value={status.active_connections}
              />
              <StatCard
                icon={<TrendingUp className="h-4 w-4" />}
                label={t("proxy.panel.stats.totalRequests")}
                value={status.total_requests}
              />
              <StatCard
                icon={<Clock className="h-4 w-4" />}
                label={t("proxy.panel.stats.successRate")}
                value={`${status.success_rate.toFixed(1)}%`}
                variant={status.success_rate > 90 ? "success" : "warning"}
              />
              <StatCard
                icon={<Clock className="h-4 w-4" />}
                label={t("proxy.panel.stats.uptime")}
                value={formatUptime(status.uptime_seconds)}
              />
            </div>
          </div>
        ) : (
          <div className="space-y-6">
            {/* [8] Basic settings — address/port (only when stopped) */}
            <div className="rounded-lg border border-border bg-muted/40 p-4 space-y-4">
              <div>
                <h4 className="text-sm font-semibold">
                  {t("proxy.settings.basic.title")}
                </h4>
                <p className="text-xs text-muted-foreground">
                  {t("proxy.settings.basic.description")}
                </p>
              </div>

              <div className="grid gap-4 md:grid-cols-2">
                <div className="space-y-2">
                  <Label htmlFor="listen-address">
                    {t("proxy.settings.fields.listenAddress.label")}
                  </Label>
                  <Input
                    id="listen-address"
                    value={listenAddress}
                    onChange={(e) => setListenAddress(e.target.value)}
                    onBlur={commitOnBlur}
                    onKeyDown={commitOnEnter}
                    aria-invalid={Boolean(addressError)}
                    aria-describedby={
                      addressError
                        ? "listen-address-error listen-address-hint"
                        : "listen-address-hint"
                    }
                    placeholder={t(
                      "proxy.settings.fields.listenAddress.placeholder",
                    )}
                  />
                  <FieldError
                    id="listen-address-error"
                    message={addressError}
                  />
                  <p
                    id="listen-address-hint"
                    className="text-xs text-muted-foreground"
                  >
                    {t("proxy.settings.fields.listenAddress.description")}
                  </p>
                </div>

                <div className="space-y-2">
                  <Label htmlFor="listen-port">
                    {t("proxy.settings.fields.listenPort.label")}
                  </Label>
                  <Input
                    id="listen-port"
                    type="number"
                    value={listenPort}
                    onChange={(e) => setListenPort(e.target.value)}
                    onBlur={commitOnBlur}
                    onKeyDown={commitOnEnter}
                    aria-invalid={Boolean(portError)}
                    aria-describedby={
                      portError
                        ? "listen-port-error listen-port-hint"
                        : "listen-port-hint"
                    }
                    placeholder={t(
                      "proxy.settings.fields.listenPort.placeholder",
                    )}
                  />
                  <FieldError id="listen-port-error" message={portError} />
                  <p
                    id="listen-port-hint"
                    className="text-xs text-muted-foreground"
                  >
                    {t("proxy.settings.fields.listenPort.description")}
                  </p>
                </div>
              </div>

              <div className="flex items-center justify-between gap-3">
                <p className="text-xs text-muted-foreground">
                  {t("common.autoSave.onBlurHint")}
                </p>
                <AutoSaveStatus
                  status={basicAutoSave.status}
                  error={basicAutoSave.error}
                />
              </div>

              <ProxyAccessTokens />
            </div>

            {/* Stopped hint */}
            <div className="text-center py-6 text-muted-foreground">
              <div className="mx-auto w-16 h-16 rounded-full bg-muted flex items-center justify-center mb-4">
                <Server className="h-8 w-8" />
              </div>
              <p className="text-base font-medium text-foreground mb-1">
                {t("proxy.panel.stoppedTitle")}
              </p>
              <p className="text-sm text-muted-foreground">
                {t("proxy.panel.stoppedDescription")}
              </p>
            </div>
          </div>
        )}
      </section>
      <ConfirmDialog
        isOpen={pendingExposedSave !== null}
        variant="destructive"
        title={t("proxy.settings.exposeConfirm.title")}
        message={t("proxy.settings.exposeConfirm.message", {
          address: pendingExposedSave?.address ?? "",
        })}
        confirmText={t("proxy.settings.exposeConfirm.confirm")}
        onConfirm={confirmExposedSave}
        onCancel={cancelExposedSave}
      />
    </>
  );
}
