import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { Save } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useProvidersQuery } from "@/lib/query/queries";
import { useGlobalProxyConfig } from "@/lib/query/proxy";
import {
  PROXY_TOOL_APPS,
  proxyToolsApi,
  type CaptureSettings,
  type ResponseCacheSettings,
  type ShadowSettings,
} from "@/lib/api/proxyTools";
import type { AppId } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";
import { SecretScanSettings } from "./SecretScanSettings";
import { OtelSettingsSection } from "./OtelSettings";

const selectClass =
  "h-9 rounded-md border border-input bg-background px-2 text-sm";

const toInt = (value: string, fallback: number) => {
  const n = Number(value);
  return Number.isFinite(n) && n >= 0 ? Math.round(n) : fallback;
};

function Section({
  title,
  description,
  children,
}: {
  title: string;
  description: string;
  children: React.ReactNode;
}) {
  return (
    <section className="space-y-3 rounded-lg border border-border/50 p-4">
      <div>
        <h4 className="text-sm font-semibold">{title}</h4>
        <p className="text-xs text-muted-foreground">{description}</p>
      </div>
      {children}
    </section>
  );
}

function useSaved<T>(
  queryKey: readonly unknown[],
  saveFn: (value: T) => Promise<T>,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: saveFn,
    onSuccess: (saved) => {
      queryClient.setQueryData(queryKey, saved);
      toast.success(t("proxyTools.saved"));
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
}

/** PX-03: opt-in body capture. */
export function CaptureSettingsSection() {
  const { t } = useTranslation();
  const key = ["proxyTools", "capture"] as const;
  const { data } = useQuery({
    queryKey: key,
    queryFn: () => proxyToolsApi.getCaptureSettings(),
  });
  const [draft, setDraft] = useState<CaptureSettings>({
    enabled: false,
    maxBodyKb: 256,
  });
  useEffect(() => {
    if (data) setDraft(data);
  }, [data]);
  const save = useSaved(key, (v: CaptureSettings) =>
    proxyToolsApi.saveCaptureSettings(v),
  );
  return (
    <Section
      title={t("proxyTools.capture.title")}
      description={t("proxyTools.capture.description")}
    >
      <div className="flex flex-wrap items-center gap-4">
        <label className="flex items-center gap-2 text-sm">
          <Switch
            checked={draft.enabled}
            aria-label={t("proxyTools.capture.enabled")}
            onCheckedChange={(enabled) => setDraft({ ...draft, enabled })}
          />
          {t("proxyTools.capture.enabled")}
        </label>
        <label className="flex items-center gap-2 text-sm">
          {t("proxyTools.capture.maxBodyKb")}
          <Input
            className="h-8 w-24"
            type="number"
            min={1}
            value={draft.maxBodyKb}
            onChange={(e) =>
              setDraft({
                ...draft,
                maxBodyKb: toInt(e.target.value, draft.maxBodyKb),
              })
            }
          />
        </label>
        <Button size="sm" onClick={() => save.mutate(draft)}>
          <Save className="mr-1 h-4 w-4" />
          {t("common.save")}
        </Button>
      </div>
    </Section>
  );
}

/** PX-12: `/metrics` endpoint. */
export function MetricsSettingsSection() {
  const { t } = useTranslation();
  const key = ["proxyTools", "metrics"] as const;
  const { data } = useQuery({
    queryKey: key,
    queryFn: () => proxyToolsApi.getMetricsSettings(),
  });
  const { data: global } = useGlobalProxyConfig();
  const save = useSaved(key, (v: { enabled: boolean }) =>
    proxyToolsApi.saveMetricsSettings(v),
  );
  const host = global?.listenAddress ?? "127.0.0.1";
  const port = global?.listenPort ?? 15721;
  const lan = !["127.0.0.1", "localhost", "::1"].includes(host);
  return (
    <Section
      title={t("proxyTools.metrics.title")}
      description={t("proxyTools.metrics.description")}
    >
      <label className="flex items-center gap-2 text-sm">
        <Switch
          checked={data?.enabled ?? false}
          aria-label={t("proxyTools.metrics.enabled")}
          onCheckedChange={(enabled) => save.mutate({ enabled })}
        />
        {t("proxyTools.metrics.enabled")}
      </label>
      <code className="block text-xs text-muted-foreground">
        {`http://${host}:${port}/metrics`}
      </code>
      {lan && (
        <p className="text-xs text-amber-600">
          {t("proxyTools.metrics.lanToken")}
        </p>
      )}
    </Section>
  );
}

/** PX-09: per-app response cache. */
function CacheSettingsForm({ appType }: { appType: AppId }) {
  const { t } = useTranslation();
  const key = ["proxyTools", "cache", appType] as const;
  const { data } = useQuery({
    queryKey: key,
    queryFn: () => proxyToolsApi.getResponseCacheSettings(appType),
  });
  const [draft, setDraft] = useState<ResponseCacheSettings>({
    enabled: false,
    ttlSeconds: 300,
    maxEntries: 256,
    force: false,
  });
  useEffect(() => {
    if (data) setDraft(data);
  }, [data]);
  const save = useSaved(key, (v: ResponseCacheSettings) =>
    proxyToolsApi.saveResponseCacheSettings(appType, v),
  );
  return (
    <Section
      title={t("proxyTools.cache.title")}
      description={t("proxyTools.cache.description")}
    >
      <div className="flex flex-wrap items-center gap-4">
        <label className="flex items-center gap-2 text-sm">
          <Switch
            checked={draft.enabled}
            aria-label={t("proxyTools.cache.enabled")}
            onCheckedChange={(enabled) => setDraft({ ...draft, enabled })}
          />
          {t("proxyTools.cache.enabled")}
        </label>
        <label className="flex items-center gap-2 text-sm">
          {t("proxyTools.cache.ttlSeconds")}
          <Input
            className="h-8 w-24"
            type="number"
            min={1}
            value={draft.ttlSeconds}
            onChange={(e) =>
              setDraft({
                ...draft,
                ttlSeconds: toInt(e.target.value, draft.ttlSeconds),
              })
            }
          />
        </label>
        <label className="flex items-center gap-2 text-sm">
          {t("proxyTools.cache.maxEntries")}
          <Input
            className="h-8 w-24"
            type="number"
            min={1}
            value={draft.maxEntries}
            onChange={(e) =>
              setDraft({
                ...draft,
                maxEntries: toInt(e.target.value, draft.maxEntries),
              })
            }
          />
        </label>
        <label className="flex items-center gap-2 text-sm">
          <Switch
            checked={draft.force}
            aria-label={t("proxyTools.cache.force")}
            onCheckedChange={(force) => setDraft({ ...draft, force })}
          />
          {t("proxyTools.cache.force")}
        </label>
        <Button size="sm" onClick={() => save.mutate(draft)}>
          <Save className="mr-1 h-4 w-4" />
          {t("common.save")}
        </Button>
      </div>
    </Section>
  );
}

/** PX-05: per-app shadow provider. */
function ShadowSettingsForm({ appType }: { appType: AppId }) {
  const { t } = useTranslation();
  const key = ["proxyTools", "shadow", appType] as const;
  const { data } = useQuery({
    queryKey: key,
    queryFn: () => proxyToolsApi.getShadowSettings(appType),
  });
  const { data: providerData } = useProvidersQuery(appType);
  const providers = Object.values(providerData?.providers ?? {});
  const [draft, setDraft] = useState<ShadowSettings>({
    enabled: false,
    providerId: null,
    samplePercent: 10,
  });
  useEffect(() => {
    if (data) setDraft(data);
  }, [data]);
  const save = useSaved(key, (v: ShadowSettings) =>
    proxyToolsApi.saveShadowSettings(appType, v),
  );
  return (
    <Section
      title={t("proxyTools.shadow.title")}
      description={t("proxyTools.shadow.description")}
    >
      <div className="flex flex-wrap items-center gap-4">
        <label className="flex items-center gap-2 text-sm">
          <Switch
            checked={draft.enabled}
            aria-label={t("proxyTools.shadow.enabled")}
            onCheckedChange={(enabled) => setDraft({ ...draft, enabled })}
          />
          {t("proxyTools.shadow.enabled")}
        </label>
        <label className="flex items-center gap-2 text-sm">
          {t("proxyTools.shadow.provider")}
          <select
            className={selectClass}
            value={draft.providerId ?? ""}
            onChange={(e) =>
              setDraft({ ...draft, providerId: e.target.value || null })
            }
          >
            <option value="">{t("proxyTools.routing.chooseProvider")}</option>
            {providers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-2 text-sm">
          {t("proxyTools.shadow.samplePercent")}
          <Input
            className="h-8 w-20"
            type="number"
            min={0}
            max={100}
            value={draft.samplePercent}
            onChange={(e) =>
              setDraft({
                ...draft,
                samplePercent: Math.min(
                  100,
                  toInt(e.target.value, draft.samplePercent),
                ),
              })
            }
          />
        </label>
        <Button size="sm" onClick={() => save.mutate(draft)}>
          <Save className="mr-1 h-4 w-4" />
          {t("common.save")}
        </Button>
      </div>
    </Section>
  );
}

/** Traffic tools: capture, metrics, and per-app cache / shadow testing. */
export function ProxyToolsPanel() {
  const { t } = useTranslation();
  return (
    <div className="space-y-4">
      <CaptureSettingsSection />
      <MetricsSettingsSection />
      <OtelSettingsSection />
      <Tabs defaultValue="claude" className="w-full">
        <TabsList className="grid w-full grid-cols-3">
          {PROXY_TOOL_APPS.map((app) => (
            <TabsTrigger key={app} value={app}>
              {t(`apps.${app}`)}
            </TabsTrigger>
          ))}
        </TabsList>
        {PROXY_TOOL_APPS.map((app) => (
          <TabsContent key={app} value={app} className="mt-4 space-y-4">
            <CacheSettingsForm appType={app} />
            <ShadowSettingsForm appType={app} />
            <SecretScanSettings appType={app} />
          </TabsContent>
        ))}
      </Tabs>
    </div>
  );
}
