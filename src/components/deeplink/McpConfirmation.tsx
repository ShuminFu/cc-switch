import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, Eye, EyeOff } from "lucide-react";
import { Checkbox } from "@/components/ui/checkbox";
import { mcpApi } from "@/lib/api/mcp";
import { DeepLinkImportRequest } from "../../lib/api/deeplink";
import { decodeBase64Utf8 } from "../../lib/utils/base64";
import { queryKeys } from "@/lib/query/keys";
import { logger } from "@/lib/log";

interface McpSpec {
  command?: string;
  args?: unknown[];
  env?: Record<string, unknown>;
  url?: string;
  type?: string;
}

/**
 * Commands that run arbitrary shell code. Deep links come from untrusted web
 * pages, so these deserve an explicit warning (FEAT-05).
 */
const SHELL_INTERPRETERS =
  /(^|[\\/])(sh|bash|zsh|fish|dash|cmd(\.exe)?|powershell(\.exe)?|pwsh(\.exe)?)$/i;
const PIPE_TO_SHELL = /\b(curl|wget|iwr|irm)\b[^|]*\|\s*(sh|bash|zsh|iex)\b/i;

export function isRiskyMcpCommand(spec: McpSpec): boolean {
  const command = (spec.command ?? "").trim();
  if (!command) return false;
  if (SHELL_INTERPRETERS.test(command)) return true;
  const joined = [command, ...(spec.args ?? []).map(String)].join(" ");
  return (
    PIPE_TO_SHELL.test(joined) || /\s-(c|Command|EncodedCommand)\b/.test(joined)
  );
}

/** Env var names that usually hold credentials; their values are masked. */
const SECRET_ENV_KEY =
  /(key|token|secret|passw(or)?d|pwd|auth|credential|private|session|cookie)/i;

export function isSecretEnvKey(key: string): boolean {
  return SECRET_ENV_KEY.test(key);
}

export function maskEnvValue(value: string): string {
  if (!value) return "";
  return "•".repeat(Math.min(Math.max(value.length, 4), 12));
}

/** FEAT-05: env vars with values; secret-looking values masked until revealed. */
export function EnvVarList({ env }: { env: Record<string, unknown> }) {
  const { t } = useTranslation();
  const [revealed, setRevealed] = useState<Record<string, boolean>>({});
  const entries = Object.entries(env);
  return (
    <div className="text-xs text-muted-foreground mt-1">
      <div>{t("deeplink.mcp.envKeys")}:</div>
      <ul className="mt-0.5 space-y-0.5 font-mono">
        {entries.map(([key, raw]) => {
          const value = raw == null ? "" : String(raw);
          const secret = isSecretEnvKey(key);
          const shown = !secret || revealed[key];
          return (
            <li key={key} className="flex items-center gap-1 break-all">
              <span className="text-foreground">{key}</span>
              <span>=</span>
              <span data-testid={`env-value-${key}`}>
                {shown ? value : maskEnvValue(value)}
              </span>
              {secret && value && (
                <button
                  type="button"
                  className="ml-1 rounded-sm p-0.5 hover:bg-muted"
                  aria-label={t(
                    shown
                      ? "deeplink.mcp.hideValue"
                      : "deeplink.mcp.revealValue",
                    { key },
                  )}
                  aria-pressed={shown}
                  onClick={() =>
                    setRevealed((prev) => ({ ...prev, [key]: !prev[key] }))
                  }
                >
                  {shown ? (
                    <EyeOff className="h-3 w-3" />
                  ) : (
                    <Eye className="h-3 w-3" />
                  )}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export function McpConfirmation({
  request,
  onChange,
}: {
  request: DeepLinkImportRequest;
  onChange?: (patch: Partial<DeepLinkImportRequest>) => void;
}) {
  const { t } = useTranslation();

  const mcpServers = useMemo<Record<string, McpSpec> | null>(() => {
    if (!request.config) return null;
    try {
      const decoded = decodeBase64Utf8(request.config);
      const parsed = JSON.parse(decoded);
      return parsed.mcpServers || {};
    } catch (e) {
      logger.error("Failed to parse MCP config:", e);
      return null;
    }
  }, [request.config]);

  const { data: existingServers } = useQuery({
    queryKey: queryKeys.mcp.all,
    queryFn: () => mcpApi.getAllServers(),
  });

  const targetApps = request.apps?.split(",") || [];
  const entries = Object.entries(mcpServers || {});
  const serverCount = entries.length;
  const existingIds = entries
    .map(([id]) => id)
    .filter((id) => existingServers && id in existingServers);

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
              className="px-2 py-1 bg-primary/10 text-primary text-xs rounded-sm capitalize"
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
        <div className="mt-1 space-y-2 max-h-64 overflow-auto border rounded-sm p-2 bg-muted/30">
          {entries.map(([id, spec]) => {
            const risky = isRiskyMcpCommand(spec);
            const exists = existingIds.includes(id);
            return (
              <div
                key={id}
                className={`p-2 bg-background rounded-sm border ${risky ? "border-red-500/60" : ""}`}
              >
                <div className="flex items-center gap-2">
                  <span className="font-semibold text-sm">{id}</span>
                  {exists && (
                    <span className="text-[11px] px-1.5 py-0.5 rounded-sm bg-muted text-muted-foreground">
                      {t("deeplink.mcp.alreadyExists")}
                    </span>
                  )}
                </div>
                {spec.command ? (
                  <div className="text-xs text-muted-foreground mt-1 font-mono break-all">
                    {t("deeplink.mcp.command")}:{" "}
                    {[spec.command, ...(spec.args ?? []).map(String)].join(" ")}
                  </div>
                ) : (
                  <div className="text-xs text-muted-foreground mt-1 font-mono break-all">
                    URL: {spec.url}
                  </div>
                )}
                {spec.env && Object.keys(spec.env).length > 0 && (
                  <EnvVarList env={spec.env} />
                )}
                {risky && (
                  <div className="mt-1 flex items-center gap-1 text-xs text-red-600 dark:text-red-400">
                    <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                    <span>{t("deeplink.mcp.riskyCommand")}</span>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {existingIds.length > 0 && (
        <label className="flex items-start gap-2 text-sm cursor-pointer">
          <Checkbox
            checked={request.mergeExistingMcpApps === true}
            onCheckedChange={(checked) =>
              onChange?.({ mergeExistingMcpApps: checked === true })
            }
          />
          <span>
            {t("deeplink.mcp.mergeExisting", { count: existingIds.length })}
          </span>
        </label>
      )}

      {request.enabled && (
        <div className="text-yellow-600 dark:text-yellow-500 text-sm flex items-center gap-2">
          <span>⚠️</span>
          <span>{t("deeplink.mcp.enabledWarning")}</span>
        </div>
      )}
    </div>
  );
}
