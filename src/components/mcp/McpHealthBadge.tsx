import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Activity, KeyRound, Loader2, LogOut } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { toast } from "@/lib/toast";
import { mcpRegistryApi, type McpHealthResult } from "@/lib/api/mcpRegistry";

export const mcpHealthKey = ["mcp", "health"] as const;

/** Cached health results (PL-12), shared by every row. */
export function useMcpHealth() {
  return useQuery({
    queryKey: mcpHealthKey,
    queryFn: () => mcpRegistryApi.health(),
    staleTime: Infinity,
  });
}

const STATUS_CLASS: Record<McpHealthResult["status"], string> = {
  ok: "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300",
  failed: "bg-red-500/15 text-red-700 dark:text-red-300",
  timeout: "bg-amber-500/15 text-amber-700 dark:text-amber-300",
  needsSignIn: "bg-sky-500/15 text-sky-700 dark:text-sky-300",
};

function describe(
  t: (key: string, opts?: Record<string, unknown>) => string,
  r: McpHealthResult,
): string {
  const when = new Date(r.checkedAt).toLocaleString();
  const parts = [t("mcp.health.checkedAt", { when })];
  if (r.tools.length) parts.push(r.tools.join(", "));
  // OB-11: what the tool definitions cost in the context window.
  if (r.contextTokens !== null && r.contextTokens !== undefined) {
    parts.push(
      t("mcp.contextCost.serverTokens", {
        tokens: r.contextTokens.toLocaleString(),
      }),
    );
  }
  if (r.message) parts.push(r.message);
  return parts.join("\n");
}

/** Status badge plus a "Test" button for one configured server. */
export function McpHealthControl({ serverId }: { serverId: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data } = useMcpHealth();
  const result = data?.[serverId];
  const remember = (r: McpHealthResult) =>
    queryClient.setQueryData<Record<string, McpHealthResult>>(
      mcpHealthKey,
      (prev) => ({ ...(prev ?? {}), [serverId]: r }),
    );
  // EX-04: OAuth sign-in in the system browser, used for checks only.
  const signIn = useMutation({
    mutationFn: () => mcpRegistryApi.signIn(serverId),
    onSuccess: remember,
    onError: (e) => toast.error(t("mcp.health.signInFailed"), { error: e }),
  });
  const signOut = useMutation({
    mutationFn: async () => {
      await mcpRegistryApi.signOut(serverId);
      return mcpRegistryApi.test(serverId);
    },
    onSuccess: remember,
    onError: (e) => toast.error(t("common.error"), { description: String(e) }),
  });
  const test = useMutation({
    mutationFn: () => mcpRegistryApi.test(serverId),
    onSuccess: (r) => {
      remember(r);
      if (r.status !== "ok" && r.status !== "needsSignIn") {
        toast.error(t(`mcp.health.status.${r.status}`), {
          description: r.message ?? undefined,
        });
      }
    },
    onError: (e) => toast.error(t("common.error"), { description: String(e) }),
  });

  return (
    <div className="flex items-center gap-1 flex-shrink-0">
      {result && (
        <span
          className={cn(
            "rounded px-1.5 py-0.5 text-[10px] font-medium whitespace-pre-line",
            STATUS_CLASS[result.status],
          )}
          title={describe(t, result)}
          data-testid={`mcp-health-${serverId}`}
        >
          {result.status === "ok"
            ? t("mcp.health.tools", { count: result.tools.length })
            : t(`mcp.health.status.${result.status}`)}
        </span>
      )}
      {result?.status === "needsSignIn" && (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="h-7 px-2 text-xs"
          onClick={() => signIn.mutate()}
          disabled={signIn.isPending}
          title={t("mcp.health.signInHint")}
        >
          {signIn.isPending ? (
            <Loader2 size={12} className="mr-1 animate-spin" />
          ) : (
            <KeyRound size={12} className="mr-1" />
          )}
          {t("mcp.health.signIn")}
        </Button>
      )}
      {result?.signedIn && result.status !== "needsSignIn" && (
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-7 w-7"
          onClick={() => signOut.mutate()}
          disabled={signOut.isPending}
          aria-label={t("mcp.health.signOut")}
          title={t("mcp.health.signOut")}
        >
          <LogOut size={14} />
        </Button>
      )}
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className="h-7 w-7"
        onClick={() => test.mutate()}
        disabled={test.isPending}
        aria-label={t("mcp.health.test")}
        title={t("mcp.health.testHint")}
      >
        {test.isPending ? (
          <Loader2 size={14} className="animate-spin" />
        ) : (
          <Activity size={14} />
        )}
      </Button>
    </div>
  );
}
