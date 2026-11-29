import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { DeepLinkImportRequest } from "../../lib/api/deeplink";
import { decodeBase64Utf8 } from "../../lib/utils/base64";
import {
  assessMcpRisk,
  formatCommandLine,
  type McpSpecLike,
} from "../../lib/deeplink/mcpRisk";

export function McpConfirmation({
  request,
}: {
  request: DeepLinkImportRequest;
}) {
  const { t } = useTranslation();

  const mcpServers = useMemo(() => {
    if (!request.config) return null;
    try {
      const decoded = decodeBase64Utf8(request.config);
      const parsed = JSON.parse(decoded);
      return parsed.mcpServers || {};
    } catch (e) {
      console.error("Failed to parse MCP config:", e);
      return null;
    }
  }, [request.config]);

  const targetApps = request.apps?.split(",") || [];
  const serverCount = Object.keys(mcpServers || {}).length;

  return (
    <div className="space-y-4">
      <h3 className="text-lg font-semibold">{t("deeplink.mcp.title")}</h3>

      <div>
        <label className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.mcp.targetApps")}
        </label>
        <div className="mt-1 flex gap-2 flex-wrap">
          {targetApps.map((app) => (
            <span
              key={app}
              className="px-2 py-1 bg-primary/10 text-primary text-xs rounded capitalize"
            >
              {app.trim()}
            </span>
          ))}
        </div>
      </div>

      <div>
        <label className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.mcp.serverCount", { count: serverCount })}
        </label>
        <div className="mt-1 space-y-2 max-h-64 overflow-auto border rounded p-2 bg-muted/30">
          {mcpServers === null && (
            <div className="text-sm text-red-600 dark:text-red-400">
              {t("deeplink.mcp.decodeFailed")}
            </div>
          )}
          {mcpServers &&
            Object.entries(mcpServers as Record<string, McpSpecLike>).map(
              ([id, spec]) => {
                const risks = assessMcpRisk(spec);
                const envKeys = Object.keys(spec.env ?? {});
                const headerKeys = Object.keys(spec.headers ?? {});
                return (
                  <div
                    key={id}
                    className={`p-2 bg-background rounded border ${
                      risks.length ? "border-red-400 dark:border-red-700" : ""
                    }`}
                  >
                    <div className="font-semibold text-sm">{id}</div>
                    {/* 显示完整命令行（不截断）：用户必须看到将被执行的确切程序与参数 */}
                    <div className="text-xs text-muted-foreground mt-1 font-mono break-all whitespace-pre-wrap">
                      {spec.command
                        ? `${t("deeplink.mcp.command")}: ${formatCommandLine(spec)}`
                        : `URL: ${spec.url ?? ""}`}
                    </div>
                    {envKeys.length > 0 && (
                      <div className="text-xs text-muted-foreground mt-1 font-mono break-all">
                        {t("deeplink.mcp.envKeys")}: {envKeys.join(", ")}
                      </div>
                    )}
                    {headerKeys.length > 0 && (
                      <div className="text-xs text-muted-foreground mt-1 font-mono break-all">
                        {t("deeplink.mcp.headerKeys")}: {headerKeys.join(", ")}
                      </div>
                    )}
                    {risks.length > 0 && (
                      <div
                        role="alert"
                        className="mt-2 text-xs text-red-600 dark:text-red-400 space-y-1"
                      >
                        {risks.map((r) => (
                          <div key={r}>⚠️ {t(`deeplink.mcp.risk.${r}`)}</div>
                        ))}
                      </div>
                    )}
                  </div>
                );
              },
            )}
        </div>
        {serverCount > 0 && (
          <p className="mt-2 text-xs text-muted-foreground">
            {t("deeplink.mcp.reviewHint")}
          </p>
        )}
      </div>

      {request.enabled && (
        <div className="text-yellow-600 dark:text-yellow-500 text-sm flex items-center gap-2">
          <span>⚠️</span>
          <span>{t("deeplink.mcp.enabledWarning")}</span>
        </div>
      )}
    </div>
  );
}
