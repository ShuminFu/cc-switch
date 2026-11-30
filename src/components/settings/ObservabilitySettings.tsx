/**
 * Observability settings of the local routing server: the opt-in Prometheus
 * `/metrics` endpoint (CCS-707). Loaded lazily from the proxy settings tab.
 */
import { BarChart3 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { ToggleRow } from "@/components/ui/toggle-row";
import type { SettingsFormState } from "@/hooks/useSettings";

export interface ObservabilitySettingsProps {
  settings: SettingsFormState;
  onAutoSave: (updates: Partial<SettingsFormState>) => Promise<boolean | void>;
}

export default function ObservabilitySettings({
  settings,
  onAutoSave,
}: ObservabilitySettingsProps) {
  const { t } = useTranslation();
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
    </div>
  );
}
