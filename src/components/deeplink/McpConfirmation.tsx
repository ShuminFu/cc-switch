import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, Eye, EyeOff } from "lucide-react";
import {
  DeepLinkImportRequest,
  McpDeeplinkPreviewServer,
  deeplinkApi,
} from "../../lib/api/deeplink";
import type { McpServerSpec } from "@/types";
import { Checkbox } from "@/components/ui/checkbox";
import { cn } from "@/lib/utils";
import { mcpKeys } from "@/lib/query/keys";
import { extractErrorMessage, translateCommandError } from "@/utils/errorUtils";

const MASK = "****";

const transportOf = (spec: McpServerSpec): string =>
  spec.type ?? (spec.command ? "stdio" : spec.url ? "http" : "unknown");

const isStdio = (spec: McpServerSpec) => transportOf(spec) === "stdio";

function Field({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div className="grid grid-cols-[5.5rem_1fr] gap-2 items-start">
      <span className="text-muted-foreground">{label}</span>
      <div className="min-w-0 break-all whitespace-pre-wrap">{children}</div>
    </div>
  );
}

function KeyValueList({
  entries,
  revealed,
}: {
  entries: Array<[string, string]>;
  revealed: boolean;
}) {
  return (
    <ul className="space-y-0.5">
      {entries.map(([key, value]) => (
        <li key={key}>
          {key}={revealed ? value : MASK}
        </li>
      ))}
    </ul>
  );
}

function ServerSpecBlock({ entry }: { entry: McpDeeplinkPreviewServer }) {
  const { t } = useTranslation();
  const [revealed, setRevealed] = useState(false);
  const spec = entry.server ?? {};
  const args = Array.isArray(spec.args) ? spec.args.map(String) : [];
  const env = Object.entries(spec.env ?? {}).map(
    ([k, v]) => [k, String(v)] as [string, string],
  );
  const headers = Object.entries(spec.headers ?? {}).map(
    ([k, v]) => [k, String(v)] as [string, string],
  );
  const hasSecrets = env.length > 0 || headers.length > 0;

  return (
    <div
      className="p-2 bg-background rounded border space-y-1"
      data-testid={`mcp-server-${entry.id}`}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="font-semibold text-sm break-all">{entry.id}</div>
        {!entry.existing && hasSecrets && (
          <button
            type="button"
            className="text-xs text-muted-foreground hover:text-foreground inline-flex items-center gap-1 shrink-0"
            onClick={() => setRevealed((v) => !v)}
          >
            {revealed ? (
              <EyeOff className="h-3 w-3" />
            ) : (
              <Eye className="h-3 w-3" />
            )}
            {revealed
              ? t("deeplink.mcp.hideValues")
              : t("deeplink.mcp.showValues")}
          </button>
        )}
      </div>

      {entry.conflict ? (
        <div
          className="text-xs text-amber-600 dark:text-amber-400"
          data-testid={`mcp-conflict-${entry.id}`}
        >
          {t("deeplink.mcp.conflictServer")}
        </div>
      ) : entry.existing ? (
        <div className="text-xs text-muted-foreground">
          {t("deeplink.mcp.existingServer")}
        </div>
      ) : (
        <div className="text-xs font-mono space-y-1">
          <Field label={t("deeplink.mcp.transport")}>{transportOf(spec)}</Field>
          {spec.command && (
            <Field label={t("deeplink.mcp.command")}>{spec.command}</Field>
          )}
          {args.length > 0 && (
            <Field label={t("deeplink.mcp.args")}>
              <ol className="space-y-0.5">
                {args.map((arg, index) => (
                  <li key={index}>{arg}</li>
                ))}
              </ol>
            </Field>
          )}
          {spec.cwd && <Field label={t("deeplink.mcp.cwd")}>{spec.cwd}</Field>}
          {env.length > 0 && (
            <Field label={t("deeplink.mcp.env")}>
              <KeyValueList entries={env} revealed={revealed} />
            </Field>
          )}
          {spec.url && <Field label={t("deeplink.mcp.url")}>{spec.url}</Field>}
          {headers.length > 0 && (
            <Field label={t("deeplink.mcp.headers")}>
              <KeyValueList entries={headers} revealed={revealed} />
            </Field>
          )}
        </div>
      )}
    </div>
  );
}

export function McpConfirmation({
  request,
  onValidityChange,
  enableCommandServers = false,
  onEnableCommandServersChange,
}: {
  request: DeepLinkImportRequest;
  /** Called with false while the config is loading, unparseable or empty. */
  onValidityChange?: (valid: boolean) => void;
  /** The user confirmed enabling the servers that run a command (CCS-201). */
  enableCommandServers?: boolean;
  onEnableCommandServersChange?: (enable: boolean) => void;
}) {
  const { t } = useTranslation();

  // Parsed by the backend with the same decoder the import uses, so URL-safe
  // base64 and other variants preview exactly what will be imported.
  const {
    data: preview,
    error,
    isLoading,
  } = useQuery({
    queryKey: mcpKeys.deeplinkPreview(request),
    queryFn: () => deeplinkApi.previewMcpDeeplink(request),
    retry: false,
    gcTime: 0,
  });

  const servers = preview?.servers ?? [];
  const valid = !!preview && servers.length > 0;

  useEffect(() => {
    onValidityChange?.(valid);
  }, [valid, onValidityChange]);

  const targetApps =
    preview?.targetApps ??
    (request.apps
      ?.split(",")
      .map((app) => app.trim())
      .filter(Boolean) ||
      []);
  const writesLive = preview?.writesLiveConfig ?? request.enabled === true;
  const anyStdio = servers.some((s) => !s.existing && isStdio(s.server ?? {}));
  // Servers the import would enable by running their command: only with the
  // user's explicit confirmation.
  const commandServers = servers.filter((s) => s.runsCommand && !s.conflict);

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
              {app}
            </span>
          ))}
        </div>
      </div>

      <div>
        <label className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.mcp.serverCount", { count: servers.length })}
        </label>
        <div className="mt-1 space-y-2 max-h-80 overflow-auto border rounded p-2 bg-muted/30">
          {isLoading && (
            <div className="text-xs text-muted-foreground">
              {t("common.loading")}
            </div>
          )}
          {error && (
            <div className="text-xs text-destructive break-all" role="alert">
              {t("deeplink.mcp.invalidConfig", {
                error:
                  translateCommandError(error, t) ||
                  extractErrorMessage(error) ||
                  String(error),
              })}
            </div>
          )}
          {preview && servers.length === 0 && (
            <div className="text-xs text-destructive" role="alert">
              {t("deeplink.mcp.noServers")}
            </div>
          )}
          {servers.map((entry) => (
            <ServerSpecBlock key={entry.id} entry={entry} />
          ))}
        </div>
      </div>

      <div
        data-testid="mcp-write-warning"
        className={cn(
          "text-sm flex items-start gap-2 rounded-md p-2",
          anyStdio
            ? "bg-destructive/10 text-destructive"
            : "text-yellow-700 dark:text-yellow-500",
        )}
      >
        <AlertTriangle className="h-4 w-4 mt-0.5 shrink-0" />
        <span>
          {writesLive
            ? t("deeplink.mcp.liveWriteWarning", {
                apps: targetApps.join(", "),
              })
            : t("deeplink.mcp.savedDisabledWarning")}
        </span>
      </div>

      {writesLive && commandServers.length > 0 && (
        <div
          data-testid="mcp-command-consent"
          className="rounded-lg bg-red-50 dark:bg-red-900/20 p-3 text-sm text-red-800 dark:text-red-200 space-y-2"
        >
          <div className="font-medium">
            {t("deeplink.mcp.commandServersWarning", {
              servers: commandServers.map((s) => s.id).join(", "),
            })}
          </div>
          <label className="flex items-center gap-2 text-xs">
            <Checkbox
              checked={enableCommandServers}
              onCheckedChange={(v) =>
                onEnableCommandServersChange?.(v === true)
              }
              aria-label={t("deeplink.mcp.enableCommandServers")}
            />
            {t("deeplink.mcp.enableCommandServers")}
          </label>
          {!enableCommandServers && (
            <div className="text-xs">
              {t("deeplink.mcp.commandServersStayDisabled")}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
