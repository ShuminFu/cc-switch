import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { McpServer } from "@/types";
import type { AppId } from "@/lib/api/types";
import type { McpHealthResult } from "@/lib/api/mcpRegistry";
import { APP_ICON_MAP } from "@/config/appConfig";
import { useMcpHealth } from "./McpHealthBadge";

export interface McpContextCostRow {
  id: string;
  name: string;
  tokens: number;
}

export interface McpContextCostSummary {
  total: number;
  /** Measured servers, largest first. */
  servers: McpContextCostRow[];
  /** Enabled servers without a tool listing (never tested, or failed). */
  unmeasured: string[];
}

/**
 * OB-11: estimated tokens the tool definitions of the MCP servers enabled
 * for `app` add to every request (from the cached health checks).
 */
export function contextCost(
  servers: Array<[string, McpServer]>,
  health: Record<string, McpHealthResult> | undefined,
  app: AppId,
): McpContextCostSummary {
  const rows: McpContextCostRow[] = [];
  const unmeasured: string[] = [];
  for (const [id, server] of servers) {
    if (!server.apps?.[app]) continue;
    const tokens = health?.[id]?.contextTokens;
    if (tokens === null || tokens === undefined) {
      unmeasured.push(server.name || id);
    } else {
      rows.push({ id, name: server.name || id, tokens });
    }
  }
  rows.sort((a, b) => b.tokens - a.tokens || a.name.localeCompare(b.name));
  return {
    total: rows.reduce((sum, r) => sum + r.tokens, 0),
    servers: rows,
    unmeasured,
  };
}

const formatTokens = (n: number) =>
  n >= 10_000 ? `${(n / 1000).toFixed(1)}k` : n.toLocaleString();

/** Per-app total of MCP tool-definition tokens, largest servers first. */
export function McpContextCost({
  servers,
  appIds,
}: {
  servers: Array<[string, McpServer]>;
  appIds: AppId[];
}) {
  const { t } = useTranslation();
  const { data: health } = useMcpHealth();
  const [app, setApp] = useState<AppId | undefined>(undefined);
  const selected = app && appIds.includes(app) ? app : appIds[0];
  const summary = useMemo(
    () => (selected ? contextCost(servers, health, selected) : undefined),
    [servers, health, selected],
  );
  if (!selected || !summary) return null;
  const appLabel = APP_ICON_MAP[selected]?.label ?? selected;
  const largest = summary.servers[0]?.tokens ?? 0;

  return (
    <details
      className="mb-4 rounded-xl border border-border-default px-4 py-2 text-sm"
      data-testid="mcp-context-cost"
    >
      <summary className="flex cursor-pointer items-center gap-2">
        <span className="font-medium">{t("mcp.contextCost.title")}</span>
        <select
          aria-label={t("mcp.contextCost.app")}
          className="rounded border border-border-default bg-background px-1 py-0.5 text-xs"
          value={selected}
          onClick={(e) => e.stopPropagation()}
          onChange={(e) => setApp(e.target.value as AppId)}
        >
          {appIds.map((id) => (
            <option key={id} value={id}>
              {APP_ICON_MAP[id]?.label ?? id}
            </option>
          ))}
        </select>
        <span
          className="text-muted-foreground"
          data-testid="mcp-context-cost-total"
        >
          {summary.servers.length + summary.unmeasured.length === 0
            ? t("mcp.contextCost.none", { app: appLabel })
            : t("mcp.contextCost.total", {
                tokens: formatTokens(summary.total),
              })}
        </span>
      </summary>
      <div className="mt-2 space-y-1">
        <p className="text-xs text-muted-foreground">
          {t("mcp.contextCost.hint")}
        </p>
        {summary.servers.map((row) => (
          <div key={row.id} className="flex items-center gap-2 text-xs">
            <span className="w-40 truncate" title={row.name}>
              {row.name}
            </span>
            <div className="h-1.5 flex-1 rounded bg-muted">
              <div
                className="h-1.5 rounded bg-primary/70"
                style={{
                  width: `${largest ? Math.max(2, (row.tokens / largest) * 100) : 0}%`,
                }}
              />
            </div>
            <span className="w-24 text-right tabular-nums">
              {t("mcp.contextCost.serverTokens", {
                tokens: formatTokens(row.tokens),
              })}
            </span>
          </div>
        ))}
        {summary.unmeasured.length > 0 && (
          <p className="text-xs text-amber-600 dark:text-amber-400">
            {t("mcp.contextCost.unmeasured", {
              names: summary.unmeasured.join(", "),
            })}
          </p>
        )}
      </div>
    </details>
  );
}
