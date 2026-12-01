import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Download, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { proxyApi } from "@/lib/api/proxy";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import type { CapturedMessage, InspectorEntry } from "@/types/proxy";
import { SILENT_MUTATION } from "@/lib/query/mutationErrors";
import { appLocale } from "@/lib/intlFormat";

const PHASES = [
  "clientRequest",
  "upstreamRequest",
  "upstreamStream",
  "clientResponse",
] as const;
type Phase = (typeof PHASES)[number];

/** Pretty-print JSON bodies; anything else is shown as-is. */
export function formatCapturedBody(body: string): string {
  const trimmed = body.trim();
  if (!trimmed) return "";
  try {
    return JSON.stringify(JSON.parse(trimmed), null, 2);
  } catch {
    return body;
  }
}

/** Trigger a browser download of a JSON value. */
function downloadJson(fileName: string, value: unknown) {
  const blob = new Blob([JSON.stringify(value, null, 2)], {
    type: "application/json",
  });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = fileName;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

function MessageView({ message }: { message?: CapturedMessage | null }) {
  const { t } = useTranslation();
  if (!message) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("proxy.inspector.notCaptured")}
      </p>
    );
  }
  return (
    <div className="space-y-2 text-xs">
      {(message.method || message.url || message.status !== undefined) && (
        <p className="font-mono break-all">
          {[message.method, message.url, message.status]
            .filter((part) => part !== undefined && part !== null)
            .join(" ")}
        </p>
      )}
      {message.headers.length > 0 && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 font-mono">
          {message.headers.map(([name, value], index) => (
            <div key={`${name}-${index}`} className="contents">
              <dt className="text-muted-foreground">{name}</dt>
              <dd className="break-all">{value}</dd>
            </div>
          ))}
        </dl>
      )}
      <pre className="max-h-80 overflow-auto rounded bg-muted p-2 font-mono whitespace-pre-wrap break-all">
        {formatCapturedBody(message.body) || "—"}
      </pre>
      {message.truncated && (
        <p className="text-amber-600 dark:text-amber-400">
          {t("proxy.inspector.truncated")}
        </p>
      )}
    </div>
  );
}

function EntryDetail({ entry }: { entry: InspectorEntry }) {
  const { t } = useTranslation();
  return (
    <Tabs defaultValue="clientRequest" className="w-full">
      {entry.routing && (
        <p className="mb-2 rounded border bg-muted/40 px-3 py-1.5 text-xs">
          <span className="font-medium">{t("routing.inspectorLabel")}</span>{" "}
          {entry.routing}
        </p>
      )}
      <TabsList className="grid w-full grid-cols-4">
        {PHASES.map((phase) => (
          <TabsTrigger key={phase} value={phase} className="text-xs">
            {t(`proxy.inspector.phase.${phase}`)}
          </TabsTrigger>
        ))}
      </TabsList>
      {PHASES.map((phase: Phase) => (
        <TabsContent key={phase} value={phase} className="mt-3">
          <MessageView message={entry[phase]} />
        </TabsContent>
      ))}
    </Tabs>
  );
}

/**
 * Request inspector (CCS-309): optional, memory-only capture of the last
 * proxied requests (client request, upstream request, upstream stream,
 * client response) for debugging. Off by default; disabling clears it.
 */
export function RequestInspector() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [selected, setSelected] = useState<string | null>(null);

  const { data: enabled = false } = useQuery({
    queryKey: queryKeys.proxy.inspectorEnabled,
    queryFn: () => proxyApi.getRequestInspectorEnabled(),
  });
  const { data: requests = [] } = useQuery({
    queryKey: queryKeys.proxy.inspectedRequests,
    queryFn: () => proxyApi.listInspectedRequests(),
    enabled,
    refetchInterval: enabled ? 3000 : false,
  });
  const { data: entry } = useQuery({
    queryKey: queryKeys.proxy.inspectedRequest(selected ?? ""),
    queryFn: () => proxyApi.getInspectedRequest(selected!),
    enabled: enabled && selected !== null,
  });

  const refresh = async () => {
    setSelected(null);
    await queryClient.invalidateQueries({
      queryKey: queryKeys.proxy.inspectedRequests,
    });
  };

  const toggle = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: (next: boolean) => proxyApi.setRequestInspectorEnabled(next),
    onSuccess: async (actual) => {
      queryClient.setQueryData(queryKeys.proxy.inspectorEnabled, actual);
      await refresh();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const clear = async () => {
    try {
      await proxyApi.clearInspectedRequests();
      await refresh();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const exportBundle = async () => {
    try {
      const bundle = await proxyApi.exportInspectedRequests();
      downloadJson(`cc-switch-requests-${Date.now()}.json`, bundle);
      toast.success(t("proxy.inspector.exported"));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  return (
    <div className="space-y-4" data-testid="request-inspector">
      <div className="flex items-start justify-between gap-4">
        <div className="space-y-1">
          <label
            htmlFor="request-inspector-enabled"
            className="text-sm font-medium"
          >
            {t("proxy.inspector.enable")}
          </label>
          <p className="text-xs text-muted-foreground">
            {t("proxy.inspector.description")}
          </p>
        </div>
        <Switch
          id="request-inspector-enabled"
          checked={enabled}
          disabled={toggle.isPending}
          onCheckedChange={(checked) => toggle.mutate(checked)}
        />
      </div>

      {enabled && (
        <>
          <div className="flex items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              onClick={() => void exportBundle()}
              disabled={requests.length === 0}
            >
              <Download className="mr-1.5 h-3.5 w-3.5" />
              {t("proxy.inspector.export")}
            </Button>
            <Button
              variant="outline"
              size="sm"
              onClick={() => void clear()}
              disabled={requests.length === 0}
            >
              <Trash2 className="mr-1.5 h-3.5 w-3.5" />
              {t("proxy.inspector.clear")}
            </Button>
          </div>

          {requests.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              {t("proxy.inspector.empty")}
            </p>
          ) : (
            <ul className="max-h-64 divide-y overflow-auto rounded border text-xs">
              {requests.map((request) => (
                <li key={request.traceId}>
                  <button
                    type="button"
                    onClick={() => setSelected(request.traceId)}
                    aria-pressed={selected === request.traceId}
                    className={cn(
                      "flex w-full items-center gap-2 px-3 py-1.5 text-left hover:bg-muted/60",
                      selected === request.traceId && "bg-primary/10",
                    )}
                  >
                    <span className="w-16 shrink-0 text-muted-foreground">
                      {new Date(request.startedAt).toLocaleTimeString(
                        appLocale(),
                      )}
                    </span>
                    <span className="w-12 shrink-0 font-mono">
                      {request.method ?? ""}
                    </span>
                    <span className="flex-1 truncate font-mono">
                      {request.path ?? request.upstreamUrl ?? request.traceId}
                    </span>
                    <span
                      className={cn(
                        "w-10 shrink-0 text-right font-mono",
                        request.status && request.status >= 400
                          ? "text-red-600 dark:text-red-400"
                          : "text-muted-foreground",
                      )}
                    >
                      {request.status ?? "…"}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}

          {entry && <EntryDetail entry={entry} />}
        </>
      )}
    </div>
  );
}
