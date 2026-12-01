/**
 * 请求检查器与回放（PRX-F3）
 *
 * 列出最近 50 次上游尝试（出站请求已完成改写，凭据已脱敏）。正文与回放
 * 受「记录代理请求内容」设置管辖；回放会发送真实（计费）请求，必须先确认，
 * 并经由正常的代理转发路径发出。
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Loader2, Play, Trash2, ChevronDown, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { cn } from "@/lib/utils";
import { notifyError } from "@/lib/errors/notify";
import { useProvidersQuery } from "@/lib/query/queries";
import type { AppId } from "@/lib/api";
import {
  proxyFeaturesApi,
  type InspectorEntry,
  type ReplayResult,
} from "@/lib/api/proxyFeatures";

const KEY = ["inspectorEntries"] as const;

function statusClass(status?: number | null): string {
  if (status == null) return "bg-red-500/15 text-red-600 dark:text-red-400";
  if (status < 300)
    return "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400";
  if (status === 429)
    return "bg-amber-500/15 text-amber-600 dark:text-amber-400";
  return "bg-red-500/15 text-red-600 dark:text-red-400";
}

function HeaderList({
  headers,
}: {
  headers: InspectorEntry["requestHeaders"];
}) {
  return (
    <pre className="max-h-40 overflow-auto rounded bg-muted/40 p-2 text-[11px] leading-snug">
      {headers.map((h) => `${h.name}: ${h.value}`).join("\n")}
    </pre>
  );
}

function ReplayTarget({
  entry,
  value,
  onChange,
}: {
  entry: InspectorEntry;
  value: string;
  onChange: (id: string) => void;
}) {
  const { t } = useTranslation();
  const { data } = useProvidersQuery(entry.appType as AppId);
  const providers = Object.values(data?.providers ?? {});
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger className="h-8 w-56 text-xs">
        <SelectValue placeholder={t("proxyFeatures.inspector.pickProvider")} />
      </SelectTrigger>
      <SelectContent>
        {providers.map((p) => (
          <SelectItem key={p.id} value={p.id}>
            {p.name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function EntryRow({
  entry,
  onReplay,
}: {
  entry: InspectorEntry;
  onReplay: (entry: InspectorEntry, providerId: string) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [target, setTarget] = useState(entry.providerId);

  return (
    <li
      className="rounded border border-border/40"
      data-testid={`inspector-entry-${entry.id}`}
    >
      <button
        type="button"
        className="flex w-full flex-wrap items-center gap-2 px-2 py-1.5 text-left text-xs hover:bg-muted/40"
        onClick={() => setOpen((v) => !v)}
      >
        {open ? (
          <ChevronDown className="h-3 w-3" />
        ) : (
          <ChevronRight className="h-3 w-3" />
        )}
        <span className="tabular-nums text-muted-foreground">
          {new Date(entry.startedAt).toLocaleTimeString()}
        </span>
        <Badge
          variant="secondary"
          className={cn("font-normal", statusClass(entry.status))}
        >
          {entry.status ?? t("proxyFeatures.inspector.noResponse")}
        </Badge>
        <span className="font-medium">
          {entry.appType} · {entry.providerName}
        </span>
        <span className="truncate text-muted-foreground">
          {entry.method} {entry.endpoint}
        </span>
        {entry.model && <span className="font-mono">{entry.model}</span>}
        {entry.durationMs != null && (
          <span className="tabular-nums text-muted-foreground">
            {entry.durationMs} ms
          </span>
        )}
        {entry.isReplay && (
          <Badge variant="outline" className="font-normal">
            {t("proxyFeatures.inspector.replayed")}
          </Badge>
        )}
      </button>
      {open && (
        <div className="space-y-2 border-t border-border/40 p-2 text-xs">
          <div className="break-all text-muted-foreground">{entry.url}</div>
          {entry.error && <div className="text-red-500">{entry.error}</div>}
          <div>
            <div className="mb-1 font-medium">
              {t("proxyFeatures.inspector.requestHeaders")}
            </div>
            <HeaderList headers={entry.requestHeaders} />
          </div>
          {entry.requestBody && (
            <div>
              <div className="mb-1 font-medium">
                {t("proxyFeatures.inspector.requestBody")}
              </div>
              <pre className="max-h-60 overflow-auto rounded bg-muted/40 p-2 text-[11px]">
                {entry.requestBody}
              </pre>
            </div>
          )}
          {entry.responseHeaders.length > 0 && (
            <div>
              <div className="mb-1 font-medium">
                {t("proxyFeatures.inspector.responseHeaders")}
              </div>
              <HeaderList headers={entry.responseHeaders} />
            </div>
          )}
          {entry.responseBody && (
            <div>
              <div className="mb-1 font-medium">
                {t("proxyFeatures.inspector.responseBody")}
              </div>
              <pre className="max-h-40 overflow-auto rounded bg-muted/40 p-2 text-[11px]">
                {entry.responseBody}
              </pre>
            </div>
          )}
          {entry.replayable ? (
            <div className="flex flex-wrap items-center gap-2">
              <ReplayTarget entry={entry} value={target} onChange={setTarget} />
              <Button
                size="sm"
                variant="outline"
                className="h-8"
                disabled={!target}
                onClick={() => onReplay(entry, target)}
              >
                <Play className="mr-1 h-3.5 w-3.5" />
                {t("proxyFeatures.inspector.replay")}
              </Button>
            </div>
          ) : (
            <p className="text-muted-foreground">
              {entry.contentCaptured
                ? t("proxyFeatures.inspector.notReplayableApp")
                : t("proxyFeatures.inspector.notReplayableContent")}
            </p>
          )}
        </div>
      )}
    </li>
  );
}

export function RequestInspectorPanel({ isRunning }: { isRunning: boolean }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [pending, setPending] = useState<{
    entry: InspectorEntry;
    providerId: string;
  } | null>(null);
  const [result, setResult] = useState<ReplayResult | null>(null);

  const { data, isLoading } = useQuery({
    queryKey: KEY,
    queryFn: () => proxyFeaturesApi.getInspectorEntries(),
    enabled: isRunning,
    refetchInterval: isRunning ? 4000 : false,
  });

  const clear = useMutation({
    mutationFn: () => proxyFeaturesApi.clearInspectorEntries(),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: KEY }),
  });

  const replay = async () => {
    if (!pending) return;
    try {
      const res = await proxyFeaturesApi.replayInspectorEntry(
        pending.entry.id,
        pending.providerId,
      );
      setResult(res);
      void queryClient.invalidateQueries({ queryKey: KEY });
    } catch (error) {
      notifyError(t("proxyFeatures.inspector.replayFailed"), error);
    } finally {
      setPending(null);
    }
  };

  const entries = data?.entries ?? [];

  return (
    <div className="space-y-3" data-testid="request-inspector">
      <div className="flex items-start justify-between gap-2">
        <p className="text-xs text-muted-foreground">
          {t("proxyFeatures.inspector.description")}
        </p>
        <Button
          size="sm"
          variant="ghost"
          className="h-7"
          disabled={!isRunning || entries.length === 0}
          onClick={() => clear.mutate()}
        >
          <Trash2 className="mr-1 h-3.5 w-3.5" />
          {t("proxyFeatures.inspector.clear")}
        </Button>
      </div>
      {data && !data.contentLoggingEnabled && (
        <p className="rounded border border-amber-500/30 bg-amber-500/10 p-2 text-xs text-amber-700 dark:text-amber-400">
          {t("proxyFeatures.inspector.contentOff")}
        </p>
      )}
      {!isRunning ? (
        <p className="text-xs text-muted-foreground">
          {t("proxyFeatures.inspector.notRunning")}
        </p>
      ) : isLoading ? (
        <Loader2 className="h-4 w-4 animate-spin text-muted-foreground" />
      ) : entries.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("proxyFeatures.inspector.empty")}
        </p>
      ) : (
        <ul className="max-h-[28rem] space-y-1 overflow-y-auto">
          {entries.map((entry) => (
            <EntryRow
              key={entry.id}
              entry={entry}
              onReplay={(e, providerId) => setPending({ entry: e, providerId })}
            />
          ))}
        </ul>
      )}

      {result && (
        <div className="space-y-1 rounded border border-border/50 p-2 text-xs">
          <div className="flex items-center justify-between">
            <span className="font-medium">
              {t("proxyFeatures.inspector.replayResult", {
                status: result.status,
                ms: result.durationMs,
              })}
            </span>
            <Button
              size="sm"
              variant="ghost"
              className="h-6"
              onClick={() => setResult(null)}
            >
              {t("common.close")}
            </Button>
          </div>
          <pre className="max-h-60 overflow-auto rounded bg-muted/40 p-2 text-[11px]">
            {result.body}
          </pre>
        </div>
      )}

      <ConfirmDialog
        isOpen={pending !== null}
        variant="destructive"
        title={t("proxyFeatures.inspector.confirmTitle")}
        message={t("proxyFeatures.inspector.confirmMessage")}
        confirmText={t("proxyFeatures.inspector.replay")}
        onConfirm={replay}
        onCancel={() => setPending(null)}
      />
    </div>
  );
}
