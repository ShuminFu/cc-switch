/**
 * Batch actions on the selected providers (CCS-1320): delete (one
 * confirmation for all), test endpoints (one batched call, as the health
 * dashboard does) and "Add to team bundle" (pre-fills the bundle export).
 * Lazy chunk with its copy in the `providerBatch` feature locale.
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Gauge, Loader2, Package, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { Provider } from "@/types";
import { providersApi, type AppId } from "@/lib/api";
import { vscodeApi, type EndpointLatencyResult } from "@/lib/api/vscode";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { invalidateProviderScope, queryKeys } from "@/lib/query/keys";
import { requestBundleSelection } from "@/lib/bundleSelectionRequest";
import { extractProviderCredentials } from "@/utils/providerCredentials";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Apps the team-bundle export covers. */
const BUNDLE_APPS: AppId[] = ["claude", "codex", "gemini", "opencode"];

export interface ProviderBatchBarProps {
  appId: AppId;
  selected: Provider[];
  totalCount: number;
  onSelectAll: () => void;
  onClear: () => void;
  onExit: () => void;
  /** Opens the team bundles settings; absent when not wired. */
  onAddToBundle?: () => void;
}

export default function ProviderBatchBar({
  appId,
  selected,
  totalCount,
  onSelectAll,
  onClear,
  onExit,
  onAddToBundle,
}: ProviderBatchBarProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [results, setResults] = useState<
    Array<{ name: string; result: EndpointLatencyResult | null }>
  >([]);
  const count = selected.length;

  const deleteMany = useAppMutation({
    mutationFn: async (providers: Provider[]) => {
      const failed: string[] = [];
      for (const provider of providers) {
        try {
          await providersApi.delete(provider.id, appId);
        } catch (error) {
          failed.push(`${provider.name}: ${extractErrorMessage(error)}`);
        }
      }
      return { deleted: providers.length - failed.length, failed };
    },
    onSuccess: async ({ deleted, failed }) => {
      await invalidateProviderScope(queryClient, appId);
      await queryClient.invalidateQueries({
        queryKey: queryKeys.projectBindings,
      });
      if (deleted > 0) {
        toast.success(t("providerBatch.deleted", { count: deleted }));
      }
      if (failed.length > 0) {
        toast.error(t("providerBatch.deleteFailed", { count: failed.length }), {
          description: failed.join("\n"),
        });
      }
      onExit();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const testMany = useAppMutation({
    mutationFn: async (providers: Provider[]) => {
      const urls = providers.map(
        (provider) =>
          extractProviderCredentials(provider, appId).baseUrl?.trim() || null,
      );
      const unique = [...new Set(urls.filter((u): u is string => !!u))];
      const measured =
        unique.length > 0 ? await vscodeApi.testApiEndpoints(unique) : [];
      const byUrl = new Map(measured.map((r) => [r.url, r]));
      return providers.map((provider, i) => ({
        name: provider.name,
        result: urls[i] ? (byUrl.get(urls[i]!) ?? null) : null,
      }));
    },
    onSuccess: setResults,
    onError: (error) =>
      toast.error(
        t("providerBatch.testFailed", { error: extractErrorMessage(error) }),
      ),
  });

  const canBundle = !!onAddToBundle && BUNDLE_APPS.includes(appId);

  return (
    <div
      role="toolbar"
      aria-label={t("providerBatch.toolbar")}
      className="sticky top-0 z-10 space-y-2 rounded-lg border border-border bg-background/95 px-3 py-2 backdrop-blur"
      data-testid="provider-batch-bar"
    >
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium" aria-live="polite">
          {t("providerBatch.selected", { count, total: totalCount })}
        </span>
        <Button size="sm" variant="ghost" onClick={onSelectAll}>
          {t("providerBatch.selectAll")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={onClear}
          disabled={count === 0}
        >
          {t("providerBatch.clear")}
        </Button>
        <div className="ml-auto flex flex-wrap items-center gap-1">
          <Button
            size="sm"
            variant="outline"
            disabled={count === 0 || testMany.isPending}
            onClick={() => testMany.mutate(selected)}
          >
            {testMany.isPending ? (
              <Loader2 className="mr-1 h-4 w-4 animate-spin" />
            ) : (
              <Gauge className="mr-1 h-4 w-4" />
            )}
            {t("providerBatch.test")}
          </Button>
          {canBundle && (
            <Button
              size="sm"
              variant="outline"
              disabled={count === 0}
              onClick={() => {
                requestBundleSelection(
                  appId,
                  selected.map((p) => p.id),
                );
                onAddToBundle?.();
              }}
            >
              <Package className="mr-1 h-4 w-4" />
              {t("providerBatch.addToBundle")}
            </Button>
          )}
          <Button
            size="sm"
            variant="destructive"
            disabled={count === 0 || deleteMany.isPending}
            onClick={() => setConfirmDelete(true)}
          >
            <Trash2 className="mr-1 h-4 w-4" />
            {t("providerBatch.delete")}
          </Button>
          <Button
            size="icon"
            variant="ghost"
            className="h-8 w-8"
            aria-label={t("providerBatch.exit")}
            onClick={onExit}
          >
            <X className="h-4 w-4" />
          </Button>
        </div>
      </div>

      {results.length > 0 && (
        <ul
          className="space-y-0.5 text-xs"
          data-testid="provider-batch-results"
        >
          {results.map(({ name, result }) => (
            <li key={name} className="flex justify-between gap-2">
              <span className="truncate">{name}</span>
              <span className="tabular-nums">
                {!result
                  ? t("providerBatch.noEndpoint")
                  : result.latency !== null
                    ? t("providerBatch.latency", { ms: result.latency })
                    : t("providerBatch.unreachable")}
              </span>
            </li>
          ))}
        </ul>
      )}

      <ConfirmDialog
        isOpen={confirmDelete}
        title={t("providerBatch.deleteTitle", { count })}
        message={t("providerBatch.deleteMessage", {
          count,
          names: selected.map((p) => p.name).join(", "),
        })}
        onConfirm={() => {
          setConfirmDelete(false);
          deleteMany.mutate(selected);
        }}
        onCancel={() => setConfirmDelete(false)}
      />
    </div>
  );
}
