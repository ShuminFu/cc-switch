import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { Play, Save } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { useProvidersQuery } from "@/lib/query/queries";
import {
  PROXY_TOOL_APPS,
  proxyToolsApi,
  type HookTestResult,
  type ProxyToolApp,
} from "@/lib/api/proxyTools";
import { extractErrorMessage } from "@/utils/errorUtils";

const selectClass =
  "h-9 rounded-md border border-input bg-background px-2 text-sm";

export const HOOK_TEMPLATE = `// Runs in a sandbox (32 MB, 10 s). Credential headers are hidden.
function onRequest(request) {
  // request = { url, method, headers, body }
  // request.headers["x-team"] = "core";
  return request;
}

function onResponse(response) {
  // response = { status, headers } (inspect only)
  console.log("status", response.status);
}
`;

const SAMPLE_REQUEST = JSON.stringify(
  {
    url: "https://api.example.com/v1/messages",
    method: "POST",
    headers: { "content-type": "application/json" },
    body: {
      model: "claude-sonnet-4",
      max_tokens: 64,
      messages: [{ role: "user", content: "hi" }],
    },
  },
  null,
  2,
);

/** PX-10: per-provider request/response hooks with a test console. */
export function ProviderHooksPanel() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [appType, setAppType] = useState<ProxyToolApp>("claude");
  const [providerId, setProviderId] = useState("");
  const [script, setScript] = useState("");
  const [enabled, setEnabled] = useState(true);
  const [sample, setSample] = useState(SAMPLE_REQUEST);
  const [result, setResult] = useState<HookTestResult | null>(null);

  const { data: providerData } = useProvidersQuery(appType);
  const providers = useMemo(
    () => Object.values(providerData?.providers ?? {}),
    [providerData],
  );
  const hooksKey = ["proxyTools", "hooks", appType] as const;
  const { data: hooks } = useQuery({
    queryKey: hooksKey,
    queryFn: () => proxyToolsApi.getProviderHooks(appType),
  });

  useEffect(() => {
    if (!providerId && providers.length > 0) setProviderId(providers[0].id);
  }, [providerId, providers]);

  useEffect(() => {
    const hook = hooks?.find((h) => h.providerId === providerId);
    setScript(hook?.script ?? "");
    setEnabled(hook?.enabled ?? true);
    setResult(null);
  }, [hooks, providerId]);

  const save = useMutation({
    mutationFn: () =>
      proxyToolsApi.saveProviderHook({
        appType,
        providerId,
        enabled,
        script,
        updatedAt: 0,
      }),
    onSuccess: (saved) => {
      queryClient.setQueryData(hooksKey, saved);
      toast.success(t("proxyTools.saved"));
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const runTest = useMutation({
    mutationFn: async () => {
      let request: unknown;
      try {
        request = JSON.parse(sample);
      } catch {
        throw new Error(t("proxyTools.hooks.invalidSample"));
      }
      return proxyToolsApi.testProviderHook(script, request, {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    },
    onSuccess: setResult,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <div className="space-y-4">
      <p className="text-xs text-muted-foreground">
        {t("proxyTools.hooks.description")}
      </p>
      <div className="flex flex-wrap items-center gap-3">
        <select
          className={selectClass}
          aria-label={t("proxyTools.hooks.app")}
          value={appType}
          onChange={(e) => {
            setAppType(e.target.value as ProxyToolApp);
            setProviderId("");
          }}
        >
          {PROXY_TOOL_APPS.map((app) => (
            <option key={app} value={app}>
              {t(`apps.${app}`)}
            </option>
          ))}
        </select>
        <select
          className={selectClass}
          aria-label={t("proxyTools.hooks.provider")}
          value={providerId}
          onChange={(e) => setProviderId(e.target.value)}
        >
          {providers.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
              {hooks?.some((h) => h.providerId === p.id) ? " •" : ""}
            </option>
          ))}
        </select>
        <label className="flex items-center gap-2 text-sm">
          <Switch
            checked={enabled}
            aria-label={t("proxyTools.hooks.enabled")}
            onCheckedChange={setEnabled}
          />
          {t("proxyTools.hooks.enabled")}
        </label>
        {!script && (
          <Button
            variant="outline"
            size="sm"
            onClick={() => setScript(HOOK_TEMPLATE)}
          >
            {t("proxyTools.hooks.insertTemplate")}
          </Button>
        )}
      </div>
      <Textarea
        className="min-h-[200px] font-mono text-xs"
        aria-label={t("proxyTools.hooks.script")}
        value={script}
        placeholder={t("proxyTools.hooks.scriptPlaceholder")}
        onChange={(e) => setScript(e.target.value)}
      />
      <div className="flex items-center gap-2">
        <Button
          size="sm"
          disabled={!providerId || save.isPending}
          onClick={() => save.mutate()}
        >
          <Save className="mr-1 h-4 w-4" />
          {t("common.save")}
        </Button>
        <span className="text-xs text-muted-foreground">
          {t("proxyTools.hooks.emptyDeletes")}
        </span>
      </div>

      <div className="space-y-2 rounded-lg border border-border/50 p-3">
        <h4 className="text-sm font-semibold">
          {t("proxyTools.hooks.console")}
        </h4>
        <Textarea
          className="min-h-[120px] font-mono text-xs"
          aria-label={t("proxyTools.hooks.sampleRequest")}
          value={sample}
          onChange={(e) => setSample(e.target.value)}
        />
        <Button
          variant="outline"
          size="sm"
          disabled={!script.trim() || runTest.isPending}
          onClick={() => runTest.mutate()}
        >
          <Play className="mr-1 h-4 w-4" />
          {t("proxyTools.hooks.run")}
        </Button>
        {result && (
          <div className="space-y-2 text-xs" data-testid="hook-test-result">
            <p className={result.ok ? "text-emerald-600" : "text-red-600"}>
              {result.ok
                ? t("proxyTools.hooks.ok", { ms: result.durationMs })
                : t("proxyTools.hooks.failed", { error: result.error ?? "" })}
            </p>
            {result.logs.length > 0 && (
              <pre className="max-h-40 overflow-auto rounded bg-muted p-2">
                {result.logs.join("\n")}
              </pre>
            )}
            {result.request != null && (
              <pre className="max-h-60 overflow-auto rounded bg-muted p-2">
                {JSON.stringify(result.request, null, 2)}
              </pre>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
