import { useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { DeepLinkImportRequest } from "../../lib/api/deeplink";
import { decodeBase64Utf8 } from "../../lib/utils/base64";
import {
  describeMcpServerSpec,
  revealInvisible,
} from "../../lib/deeplinkMcpPreview";

function SpecRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="mt-1 text-xs">
      <div className="text-muted-foreground">{label}</div>
      <div className="font-mono whitespace-pre-wrap break-all">{children}</div>
    </div>
  );
}

export function McpConfirmation({
  request,
}: {
  request: DeepLinkImportRequest;
}) {
  const { t } = useTranslation();

  const servers = useMemo(() => {
    if (!request.config) return null;
    try {
      const decoded = decodeBase64Utf8(request.config);
      const parsed = JSON.parse(decoded);
      const mcpServers = parsed?.mcpServers;
      if (
        typeof mcpServers !== "object" ||
        mcpServers === null ||
        Array.isArray(mcpServers)
      ) {
        return [];
      }
      return Object.entries(mcpServers as Record<string, unknown>).map(
        ([id, spec]) => ({ id, preview: describeMcpServerSpec(spec) }),
      );
    } catch (e) {
      console.error("Failed to parse MCP config:", e);
      return null;
    }
  }, [request.config]);

  const targetApps = request.apps?.split(",") || [];
  const serverCount = servers?.length ?? 0;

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
          {servers?.map(({ id, preview }) => (
            <div key={id} className="p-2 bg-background rounded border">
              <div className="font-semibold text-sm break-all">
                {revealInvisible(id)}
              </div>
              {preview.kind === "stdio" && (
                <div className="mt-1 text-xs text-yellow-700 dark:text-yellow-400">
                  {t("deeplink.mcp.localCommandNotice")}
                </div>
              )}
              {preview.commandLine !== undefined && (
                <SpecRow label={t("deeplink.mcp.command")}>
                  {preview.commandLine}
                </SpecRow>
              )}
              {preview.cwd !== undefined && (
                <SpecRow label={t("deeplink.mcp.cwd")}>{preview.cwd}</SpecRow>
              )}
              {preview.envKeys.length > 0 && (
                <SpecRow label={t("deeplink.mcp.envVars")}>
                  {preview.envKeys.join(", ")}
                </SpecRow>
              )}
              {preview.url !== undefined && (
                <SpecRow label={t("deeplink.mcp.url")}>{preview.url}</SpecRow>
              )}
              {preview.headerKeys.length > 0 && (
                <SpecRow label={t("deeplink.mcp.headers")}>
                  {preview.headerKeys.join(", ")}
                </SpecRow>
              )}
              {preview.otherFields.length > 0 && (
                <SpecRow label={t("deeplink.mcp.otherFields")}>
                  {preview.otherFields.map(({ key, value }) => (
                    <div key={key}>
                      {value === undefined ? key : `${key}: ${value}`}
                    </div>
                  ))}
                </SpecRow>
              )}
            </div>
          ))}
        </div>
      </div>

      {/* The backend writes new servers to every target app on import, whatever `enabled` says. */}
      <div className="text-yellow-600 dark:text-yellow-500 text-sm flex items-center gap-2">
        <span>⚠️</span>
        <span>{t("deeplink.mcp.enabledWarning")}</span>
      </div>
    </div>
  );
}
