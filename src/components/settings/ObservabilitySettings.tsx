/**
 * Observability settings of the local routing server: the opt-in Prometheus
 * `/metrics` endpoint (CCS-707) and OpenTelemetry trace export (CCS-708).
 * Loaded lazily from the proxy settings tab.
 */
import { useEffect, useState } from "react";
import { BarChart3, Network, FileText } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { ToggleRow } from "@/components/ui/toggle-row";
import type { SettingsFormState } from "@/hooks/useSettings";

export interface ObservabilitySettingsProps {
  settings: SettingsFormState;
  onAutoSave: (updates: Partial<SettingsFormState>) => Promise<boolean | void>;
}

/** An OTLP endpoint must be an http(s) URL; empty clears it. */
export function isValidOtelEndpoint(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed) return true;
  try {
    const url = new URL(trimmed);
    return url.protocol === "http:" || url.protocol === "https:";
  } catch {
    return false;
  }
}

export default function ObservabilitySettings({
  settings,
  onAutoSave,
}: ObservabilitySettingsProps) {
  const { t } = useTranslation();
  const saved = settings?.proxyOtelEndpoint ?? "";
  const [endpoint, setEndpoint] = useState(saved);
  useEffect(() => setEndpoint(saved), [saved]);
  const endpointValid = isValidOtelEndpoint(endpoint);
  // CCS-913: collector auth headers; a secret, so the field is masked.
  const savedHeaders = settings?.proxyOtelHeaders ?? "";
  const [headers, setHeaders] = useState(savedHeaders);
  useEffect(() => setHeaders(savedHeaders), [savedHeaders]);
  const saveHeaders = () => {
    const trimmed = headers.trim();
    if (trimmed === savedHeaders) return;
    void onAutoSave({ proxyOtelHeaders: trimmed });
  };

  const saveEndpoint = () => {
    const trimmed = endpoint.trim();
    if (!endpointValid || trimmed === saved) return;
    // An empty string clears the endpoint (export then stays off).
    void onAutoSave({ proxyOtelEndpoint: trimmed });
  };

  return (
    <div className="space-y-4">
      <ToggleRow
        icon={<BarChart3 className="h-4 w-4 text-indigo-500" />}
        anchor="proxyMetrics"
        title={t("proxy.observability.metrics")}
        description={t("proxy.observability.metricsDescription")}
        checked={settings?.proxyMetricsEnabled ?? false}
        onCheckedChange={(checked) =>
          void onAutoSave({ proxyMetricsEnabled: checked })
        }
      />
      <ToggleRow
        icon={<Network className="h-4 w-4 text-indigo-500" />}
        anchor="otelExport"
        title={t("proxy.observability.otel")}
        description={t("proxy.observability.otelDescription")}
        checked={settings?.proxyOtelEnabled ?? false}
        onCheckedChange={(checked) =>
          void onAutoSave({ proxyOtelEnabled: checked })
        }
      />
      <div
        data-settings-anchor="otelEndpoint"
        className="space-y-2 rounded-xl border border-border bg-card/50 p-4"
      >
        <label htmlFor="otel-endpoint" className="text-sm font-medium">
          {t("proxy.observability.otelEndpoint")}
        </label>
        <Input
          id="otel-endpoint"
          value={endpoint}
          placeholder="http://localhost:4318"
          aria-invalid={!endpointValid}
          onChange={(e) => setEndpoint(e.target.value)}
          onBlur={saveEndpoint}
          onKeyDown={(e) => {
            if (e.key === "Enter") saveEndpoint();
          }}
        />
        <p
          className={
            endpointValid
              ? "text-xs text-muted-foreground"
              : "text-xs text-destructive"
          }
        >
          {endpointValid
            ? t("proxy.observability.otelEndpointDescription")
            : t("proxy.observability.otelEndpointInvalid")}
        </p>
      </div>
      <div
        data-settings-anchor="otelHeaders"
        className="space-y-2 rounded-xl border border-border bg-card/50 p-4"
      >
        <label htmlFor="otel-headers" className="text-sm font-medium">
          {t("proxy.observability.otelHeaders")}
        </label>
        <Input
          id="otel-headers"
          type="password"
          autoComplete="off"
          value={headers}
          placeholder="Authorization=Bearer …"
          onChange={(e) => setHeaders(e.target.value)}
          onBlur={saveHeaders}
          onKeyDown={(e) => {
            if (e.key === "Enter") saveHeaders();
          }}
        />
        <p className="text-xs text-muted-foreground">
          {t("proxy.observability.otelHeadersDescription")}
        </p>
      </div>
      <ToggleRow
        icon={<FileText className="h-4 w-4 text-amber-500" />}
        anchor="otelCaptureContent"
        title={t("proxy.observability.otelCaptureContent")}
        description={t("proxy.observability.otelCaptureContentDescription")}
        checked={settings?.proxyOtelCaptureContent ?? false}
        onCheckedChange={(checked) =>
          void onAutoSave({ proxyOtelCaptureContent: checked })
        }
      />
    </div>
  );
}
