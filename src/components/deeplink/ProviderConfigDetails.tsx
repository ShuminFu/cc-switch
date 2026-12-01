/**
 * The config-file part of a provider deep link review (CCS-1211).
 */
import { useMemo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { b64ToUtf8, maskValue, parseDeeplinkConfig } from "./deeplinkConfig";

/** A label / value row of the review. */
export function DeeplinkField({
  label,
  children,
  alignStart = false,
  labelClassName = "",
  valueClassName = "",
}: {
  label: ReactNode;
  children: ReactNode;
  alignStart?: boolean;
  labelClassName?: string;
  valueClassName?: string;
}) {
  return (
    <div
      className={`grid grid-cols-3 ${alignStart ? "items-start" : "items-center"} gap-4`}
    >
      <div
        className={`font-medium text-sm text-muted-foreground ${labelClassName}`.trim()}
      >
        {label}
      </div>
      <div className={`col-span-2 text-sm ${valueClassName}`.trim()}>
        {children}
      </div>
    </div>
  );
}

function EnvList({
  entries,
  highlightKeys = [],
  wrap,
  indent = false,
}: {
  entries: Record<string, string>;
  highlightKeys?: string[];
  /** Wrap long keys and values; otherwise truncate them. */
  wrap: boolean;
  indent?: boolean;
}) {
  const fit = wrap ? "break-all" : "truncate";
  return (
    <>
      {Object.entries(entries).map(([key, value]) => (
        <div
          key={key}
          className={`grid grid-cols-2 gap-2 text-xs${indent ? " pl-2" : ""}`}
        >
          <span
            className={
              highlightKeys.includes(key)
                ? `font-mono ${fit} text-red-600 dark:text-red-400`
                : `font-mono ${fit} text-muted-foreground`
            }
          >
            {key}
          </span>
          <span className={`font-mono ${fit}`}>
            {maskValue(key, String(value))}
          </span>
        </div>
      ))}
    </>
  );
}

/** Source, remote host warning and parsed contents of the config file. */
export function DeeplinkConfigFileDetails({
  request,
  unusualEnvKeys,
}: {
  request: DeepLinkImportRequest;
  unusualEnvKeys: string[];
}) {
  const { t } = useTranslation();
  const parsedConfig = useMemo(
    () => parseDeeplinkConfig(request.config, request.app),
    [request.config, request.app],
  );
  const isEmbedded = !request.configUrlHost && Boolean(request.config);

  return (
    <div className="space-y-3 pt-2 border-t border-border-default">
      {/* Remote config (CCS-311): show the source host prominently */}
      {request.configUrlHost && (
        <div
          role="alert"
          className="rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-sm"
        >
          <div className="font-medium">
            {t("deeplink.remoteConfigHost", { host: request.configUrlHost })}
          </div>
          <div className="text-xs text-muted-foreground mt-1">
            {t("deeplink.remoteConfigNotice")}
          </div>
          {request.config && (
            <details className="mt-2">
              <summary className="cursor-pointer text-xs">
                {t("deeplink.remoteConfigContent")}
              </summary>
              <pre className="mt-1 text-xs font-mono bg-background p-2 rounded overflow-auto max-h-48 whitespace-pre-wrap break-all">
                {b64ToUtf8(request.config)}
              </pre>
            </details>
          )}
        </div>
      )}
      <DeeplinkField label={t("deeplink.configSource")}>
        <span className="inline-flex items-center px-2 py-0.5 rounded-md bg-blue-100 dark:bg-blue-900/30 text-blue-700 dark:text-blue-300 text-xs font-medium">
          {isEmbedded
            ? t("deeplink.configEmbedded")
            : t("deeplink.configRemote")}
        </span>
        {request.configFormat && (
          <span className="ml-2 text-xs text-muted-foreground uppercase">
            {request.configFormat}
          </span>
        )}
      </DeeplinkField>

      {parsedConfig && (
        <div className="rounded-lg bg-muted/50 p-3 space-y-2">
          <div className="text-xs font-medium text-muted-foreground uppercase tracking-wide">
            {t("deeplink.configDetails")}
          </div>

          {parsedConfig.type === "claude" && parsedConfig.env && (
            <div className="space-y-1.5">
              <EnvList
                entries={parsedConfig.env}
                highlightKeys={unusualEnvKeys}
                wrap
              />
            </div>
          )}

          {parsedConfig.type === "codex" && (
            <div className="space-y-2">
              {parsedConfig.auth &&
                Object.keys(parsedConfig.auth).length > 0 && (
                  <div className="space-y-1.5">
                    <div className="text-xs text-muted-foreground">Auth:</div>
                    <EnvList entries={parsedConfig.auth} wrap={false} indent />
                  </div>
                )}
              {parsedConfig.tomlConfig && (
                <div className="space-y-1">
                  <div className="text-xs text-muted-foreground">
                    TOML Config:
                  </div>
                  <pre className="text-xs font-mono bg-background p-2 rounded overflow-x-auto max-h-24 whitespace-pre-wrap">
                    {parsedConfig.tomlConfig.substring(0, 300)}
                    {parsedConfig.tomlConfig.length > 300 && "..."}
                  </pre>
                </div>
              )}
            </div>
          )}

          {parsedConfig.type === "gemini" && parsedConfig.env && (
            <div className="space-y-1.5">
              <EnvList entries={parsedConfig.env} wrap={false} />
            </div>
          )}
        </div>
      )}

      {request.configUrl && (
        <DeeplinkField
          label={t("deeplink.configUrl")}
          valueClassName="font-mono text-muted-foreground break-all"
        >
          {request.configUrl}
        </DeeplinkField>
      )}
    </div>
  );
}
