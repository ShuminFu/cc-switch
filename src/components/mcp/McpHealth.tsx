/**
 * MCP server health (CCS-720): a toolbar to check every server and a
 * per-server badge with status, tool count and last error. Servers imported
 * through a deep link are only started after the user approves them.
 */
import { useEffect } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Activity, Loader2, ShieldQuestion } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { Button } from "@/components/ui/button";
import { mcpApi, type McpHealth } from "@/lib/api/mcp";
import { queryKeys } from "@/lib/query/keys";
import { cn } from "@/lib/utils";
import { extractErrorMessage } from "@/utils/errorUtils";

const DOT: Record<McpHealth["status"], string> = {
  healthy: "bg-emerald-500",
  unhealthy: "bg-red-500",
  timeout: "bg-amber-500",
  unapproved: "bg-muted-foreground",
  unsupported: "bg-muted-foreground",
};

function useHealth() {
  const queryClient = useQueryClient();
  useEffect(() => {
    const unlisten = listen<McpHealth[]>("mcp-health-updated", (event) => {
      queryClient.setQueryData<Record<string, McpHealth>>(
        queryKeys.mcp.health,
        (old) => {
          const next = { ...(old ?? {}) };
          for (const health of event.payload) next[health.serverId] = health;
          return next;
        },
      );
    }).catch(() => undefined);
    return () => {
      void unlisten.then((stop) => stop?.());
    };
  }, [queryClient]);
  return useQuery({
    queryKey: queryKeys.mcp.health,
    queryFn: () => mcpApi.getHealth(),
  });
}

function useStore() {
  const queryClient = useQueryClient();
  return (results: McpHealth[]) =>
    queryClient.setQueryData<Record<string, McpHealth>>(
      queryKeys.mcp.health,
      (old) => {
        const next = { ...(old ?? {}) };
        for (const health of results) next[health.serverId] = health;
        return next;
      },
    );
}

export function McpHealthToolbar() {
  const { t } = useTranslation();
  const store = useStore();
  const checkAll = useAppMutation({
    mutationFn: () => mcpApi.checkAllHealth(),
    onSuccess: store,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  return (
    <div className="flex items-center justify-end pb-2">
      <Button
        size="sm"
        variant="outline"
        disabled={checkAll.isPending}
        onClick={() => checkAll.mutate()}
      >
        {checkAll.isPending ? (
          <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
        ) : (
          <Activity className="mr-1 h-3.5 w-3.5" />
        )}
        {t("mcpHealth.checkAll")}
      </Button>
    </div>
  );
}

export function McpHealthBadge({
  serverId,
  pendingApproval = false,
}: {
  serverId: string;
  /** The server awaits approval: it is in no app's config yet (CCS-903). */
  pendingApproval?: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const health = useHealth().data?.[serverId];
  const store = useStore();
  const check = useAppMutation({
    mutationFn: () => mcpApi.checkHealth(serverId),
    onSuccess: (result) => store([result]),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const approve = useAppMutation({
    mutationFn: () => mcpApi.approveServer(serverId),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.mcp.all });
      check.mutate();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  if (pendingApproval || health?.status === "unapproved") {
    return (
      <div className="flex shrink-0 items-center gap-1">
        <span className="text-xs text-amber-600 dark:text-amber-400">
          {t("mcpHealth.status.unapproved")}
        </span>
        <Button
          size="sm"
          variant="ghost"
          className="h-7 shrink-0 px-2 text-xs"
          title={t("mcpHealth.unapprovedHint")}
          disabled={approve.isPending}
          onClick={() => approve.mutate()}
        >
          <ShieldQuestion className="mr-1 h-3.5 w-3.5" />
          {t("mcpHealth.approve")}
        </Button>
      </div>
    );
  }

  const label = health
    ? t(`mcpHealth.status.${health.status}`)
    : t("mcpHealth.unchecked");
  const details = health
    ? [
        health.toolCount != null
          ? t("mcpHealth.tools", { count: health.toolCount })
          : null,
        t("mcpHealth.latency", { ms: health.latencyMs }),
        health.error,
      ]
        .filter(Boolean)
        .join(" · ")
    : t("mcpHealth.clickToCheck");

  return (
    <button
      type="button"
      className="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-muted"
      title={details}
      aria-label={`${label}. ${details}`}
      disabled={check.isPending}
      onClick={() => check.mutate()}
    >
      {check.isPending ? (
        <Loader2 className="h-3 w-3 animate-spin" />
      ) : (
        <span
          className={cn(
            "h-2 w-2 rounded-full",
            health ? DOT[health.status] : "border border-muted-foreground",
          )}
        />
      )}
      {label}
      {health?.toolCount != null && health.status === "healthy" && (
        <span>({health.toolCount})</span>
      )}
    </button>
  );
}
