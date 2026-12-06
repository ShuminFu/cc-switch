import { useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { DeepLinkImportRequest } from "../../lib/api/deeplink";
import { decodeBase64Utf8 } from "../../lib/utils/base64";
import { useAllMcpServers } from "@/hooks/useMcp";
import { describeMcpServer } from "./display";

function SpecField({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="grid grid-cols-[6rem_1fr] gap-2 text-xs">
      <div className="text-muted-foreground">{label}</div>
      <div className="min-w-0 font-mono break-all whitespace-pre-wrap">
        {children}
      </div>
    </div>
  );
}

export function McpConfirmation({
  request,
}: {
  request: DeepLinkImportRequest;
}) {
  const { t } = useTranslation();
  const { data: installedServers } = useAllMcpServers();

  const mcpServers = useMemo((): Record<string, unknown> | null => {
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
  // Matches the backend: enabled=false stores only and never touches live configs.
  const storeOnly = request.enabled === false;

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
          {mcpServers &&
            Object.entries(mcpServers).map(([id, spec]) => {
              const info = describeMcpServer(spec);
              const alreadyInstalled =
                !!installedServers &&
                Object.prototype.hasOwnProperty.call(installedServers, id);
              return (
                <div
                  key={id}
                  className="p-2 bg-background rounded border space-y-1"
                  data-testid="mcp-server-spec"
                >
                  <div className="font-semibold text-sm break-all">{id}</div>
                  {alreadyInstalled && (
                    <div
                      className="text-xs text-blue-700 dark:text-blue-300 bg-blue-50 dark:bg-blue-900/20 rounded px-2 py-1"
                      data-testid="mcp-already-installed"
                    >
                      {storeOnly
                        ? t("deeplink.mcp.alreadyInstalledUnchanged")
                        : t("deeplink.mcp.alreadyInstalled")}
                    </div>
                  )}
                  <SpecField label={t("deeplink.mcp.transport")}>
                    {info.transport}
                  </SpecField>
                  {info.command !== undefined && (
                    <SpecField label={t("deeplink.mcp.command")}>
                      {info.command}
                    </SpecField>
                  )}
                  {info.args.length > 0 && (
                    <SpecField label={t("deeplink.mcp.args")}>
                      <ol className="space-y-0.5">
                        {info.args.map((arg, idx) => (
                          <li key={idx}>
                            <code>{arg}</code>
                          </li>
                        ))}
                      </ol>
                    </SpecField>
                  )}
                  {info.cwd !== undefined && (
                    <SpecField label={t("deeplink.mcp.cwd")}>
                      {info.cwd}
                    </SpecField>
                  )}
                  {info.url !== undefined && (
                    <SpecField label={t("deeplink.mcp.url")}>
                      {info.url}
                    </SpecField>
                  )}
                  {info.env.length > 0 && (
                    <SpecField label={t("deeplink.mcp.env")}>
                      {info.env.map(({ key, value }) => (
                        <div key={key}>
                          <span>{key}</span>
                          <span className="text-muted-foreground">
                            {" = "}
                            {value}
                          </span>
                        </div>
                      ))}
                    </SpecField>
                  )}
                  {info.headers.length > 0 && (
                    <SpecField label={t("deeplink.mcp.headers")}>
                      {info.headers.map(({ key, value }) => (
                        <div key={key}>
                          <span>{key}</span>
                          <span className="text-muted-foreground">
                            {": "}
                            {value}
                          </span>
                        </div>
                      ))}
                    </SpecField>
                  )}
                </div>
              );
            })}
        </div>
      </div>

      {/* Must match the backend: only enabled=false skips the live-config write */}
      {!storeOnly ? (
        <div className="text-yellow-600 dark:text-yellow-500 text-sm flex items-center gap-2">
          <span>⚠️</span>
          <span>{t("deeplink.mcp.enabledWarning")}</span>
        </div>
      ) : (
        <div className="text-muted-foreground text-sm flex items-center gap-2">
          <span>ℹ️</span>
          <span>{t("deeplink.mcp.storedOnly")}</span>
        </div>
      )}
    </div>
  );
}
