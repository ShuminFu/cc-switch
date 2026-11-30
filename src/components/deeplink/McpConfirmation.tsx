import { useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { DeepLinkImportRequest } from "../../lib/api/deeplink";
import { decodeBase64Utf8 } from "../../lib/utils/base64";
import { analyzeCommand } from "@/lib/deeplink/commandRisk";
import type { McpServerSpec } from "@/types";
import { logError } from "@/lib/log";

/**
 * MCP import review (CCS-407): shows everything that will run — the command,
 * every argument (one per line, no truncation) and the environment — and
 * highlights shell/inline-script interpreters and network-fetch patterns.
 */
export function McpConfirmation({
  request,
}: {
  request: DeepLinkImportRequest;
}) {
  const { t } = useTranslation();

  const mcpServers = useMemo((): Record<string, McpServerSpec> | null => {
    if (!request.config) return null;
    try {
      const decoded = decodeBase64Utf8(request.config);
      const parsed = JSON.parse(decoded);
      return parsed.mcpServers || {};
    } catch (e) {
      logError("Failed to parse MCP config:", e);
      return null;
    }
  }, [request.config]);

  const targetApps = request.apps?.split(",") || [];
  const serverCount = Object.keys(mcpServers || {}).length;

  return (
    <div className="space-y-4">
      <h3 className="text-lg font-semibold">{t("deeplink.mcp.title")}</h3>

      <div>
        <div className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.mcp.targetApps")}
        </div>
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
        <div className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.mcp.serverCount", { count: serverCount })}
        </div>
        <div className="mt-1 space-y-2 border rounded p-2 bg-muted/30">
          {mcpServers &&
            Object.entries(mcpServers).map(([id, spec]) => (
              <McpServerReview key={id} id={id} spec={spec} />
            ))}
        </div>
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

function McpServerReview({ id, spec }: { id: string; spec: McpServerSpec }) {
  const { t } = useTranslation();
  const args = Array.isArray(spec.args) ? spec.args.map(String) : [];
  const env =
    spec.env && typeof spec.env === "object"
      ? Object.entries(spec.env as Record<string, unknown>)
      : [];
  const risk = analyzeCommand(spec.command, args);

  return (
    <div
      className="p-2 bg-background rounded border space-y-2"
      data-testid={`mcp-server-${id}`}
    >
      <div className="font-semibold text-sm break-all">{id}</div>

      {spec.command ? (
        <>
          <ReviewField label={t("deeplink.mcp.command")}>
            <div
              className={
                risk.interpreter
                  ? "font-mono text-xs break-all whitespace-pre-wrap rounded px-1 bg-red-100 text-red-800 dark:bg-red-950/50 dark:text-red-200"
                  : "font-mono text-xs break-all whitespace-pre-wrap"
              }
            >
              {spec.command}
            </div>
          </ReviewField>
          {args.length > 0 && (
            <ReviewField label={t("deeplink.mcp.args")}>
              <ol className="font-mono text-xs space-y-0.5">
                {args.map((arg, i) => (
                  <li
                    key={`${i}:${arg}`}
                    className="break-all whitespace-pre-wrap rounded bg-muted/60 px-1"
                  >
                    {arg}
                  </li>
                ))}
              </ol>
            </ReviewField>
          )}
          {(risk.interpreter || risk.networkFetch) && (
            <ul className="space-y-0.5 text-xs text-red-700 dark:text-red-300">
              {risk.interpreter && (
                <li>{t("deeplink.mcp.interpreterWarning")}</li>
              )}
              {risk.networkFetch && (
                <li>{t("deeplink.mcp.networkFetchWarning")}</li>
              )}
            </ul>
          )}
        </>
      ) : (
        <ReviewField label={t("deeplink.mcp.url")}>
          <div className="font-mono text-xs break-all">
            {String(spec.url ?? "")}
          </div>
        </ReviewField>
      )}

      {env.length > 0 && (
        <ReviewField label={t("deeplink.mcp.env")}>
          <dl className="font-mono text-xs space-y-0.5">
            {env.map(([key, value]) => (
              <div key={key} className="break-all whitespace-pre-wrap">
                <dt className="inline text-muted-foreground">{key}=</dt>
                <dd className="inline">{String(value)}</dd>
              </div>
            ))}
          </dl>
        </ReviewField>
      )}
    </div>
  );
}

function ReviewField({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div>
      <div className="text-xs font-medium text-muted-foreground">{label}</div>
      <div className="mt-0.5">{children}</div>
    </div>
  );
}
