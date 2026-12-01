import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Activity, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { mcpApi } from "@/lib/api/mcp";
import type { McpHealthReport } from "@/lib/api/bindings/mcp";

interface McpHealthCheckProps {
  serverId: string;
}

const STATUS_CLASS: Record<McpHealthReport["status"], string> = {
  ok: "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400",
  error: "bg-red-500/10 text-red-600 dark:text-red-400",
  timeout: "bg-amber-500/10 text-amber-600 dark:text-amber-400",
};

/** Per-server health check: runs initialize + tools/list (MCP-F1). */
export const McpHealthCheck: React.FC<McpHealthCheckProps> = ({ serverId }) => {
  const { t } = useTranslation();
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState<McpHealthReport | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  const run = async () => {
    setRunning(true);
    setFailure(null);
    try {
      setReport(await mcpApi.checkHealth(serverId));
    } catch (error) {
      setReport(null);
      setFailure(String(error));
    } finally {
      setRunning(false);
    }
  };

  const label = report
    ? report.status === "ok"
      ? [
          t("mcp.health.ok"),
          report.latencyMs != null
            ? t("mcp.health.latency", { ms: report.latencyMs })
            : null,
          t("mcp.health.toolCount", { count: report.tools.length }),
        ]
          .filter(Boolean)
          .join(" · ")
      : t(`mcp.health.${report.status}`)
    : failure
      ? t("mcp.health.error")
      : null;

  return (
    <div className="flex items-center gap-1 flex-shrink-0">
      {label && (
        <Tooltip>
          <TooltipTrigger asChild>
            <span
              data-testid="mcp-health-badge"
              className={`text-[11px] px-1.5 py-0.5 rounded cursor-default whitespace-nowrap ${
                STATUS_CLASS[report?.status ?? "error"]
              }`}
            >
              {label}
            </span>
          </TooltipTrigger>
          <TooltipContent className="max-w-sm whitespace-pre-wrap break-words">
            {report ? <HealthDetails report={report} /> : failure}
          </TooltipContent>
        </Tooltip>
      )}
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className="h-7 w-7"
        onClick={run}
        disabled={running}
        title={t("mcp.health.check")}
      >
        {running ? (
          <Loader2 size={14} className="animate-spin" />
        ) : (
          <Activity size={14} />
        )}
      </Button>
    </div>
  );
};

const HealthDetails: React.FC<{ report: McpHealthReport }> = ({ report }) => {
  const { t } = useTranslation();
  const server = [report.serverName, report.serverVersion]
    .filter(Boolean)
    .join(" ");
  return (
    <div className="space-y-1">
      <div>
        {t("mcp.health.transport")}: {report.transport}
        {server ? ` · ${server}` : ""}
        {report.protocolVersion ? ` · ${report.protocolVersion}` : ""}
      </div>
      {report.error && <div>{report.error}</div>}
      {report.stderrTail && (
        <div className="font-mono opacity-80">{report.stderrTail}</div>
      )}
      {report.tools.length > 0 && (
        <div>
          <div className="font-medium">{t("mcp.health.tools")}</div>
          <ul className="list-disc pl-4">
            {report.tools.map((tool) => (
              <li key={tool.name}>
                <span className="font-mono">{tool.name}</span>
                {tool.description ? ` — ${tool.description}` : ""}
              </li>
            ))}
          </ul>
          {report.toolsTruncated && <div>{t("mcp.health.truncated")}</div>}
        </div>
      )}
    </div>
  );
};
