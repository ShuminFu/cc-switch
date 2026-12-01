import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Download } from "lucide-react";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import {
  usageControlsApi,
  type ExportDataset,
  type ExportFilter,
  type ExportFormat,
} from "@/lib/api/usageControls";
import { extractErrorMessage } from "@/utils/errorUtils";
import { selectClass } from "./BudgetsPanel";

/**
 * CO-03: export the filtered request log or the trend rollups as CSV/JSON.
 * The backend shows the save dialog and uses the dashboard's own queries.
 */
export function UsageExportControls({ filter }: { filter: ExportFilter }) {
  const { t } = useTranslation();
  const [dataset, setDataset] = useState<ExportDataset>("requests");
  const [format, setFormat] = useState<ExportFormat>("csv");
  const [busy, setBusy] = useState(false);

  const run = async () => {
    setBusy(true);
    try {
      const path = await usageControlsApi.exportUsage(dataset, format, filter);
      if (path) toast.success(t("usage.export.done", { path }));
    } catch (error) {
      toast.error(
        t("usage.export.failed", { error: extractErrorMessage(error) }),
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex items-center gap-2" data-testid="usage-export">
      <select
        aria-label={t("usage.export.dataset")}
        className={selectClass}
        value={dataset}
        onChange={(e) => setDataset(e.target.value as ExportDataset)}
      >
        <option value="requests">{t("usage.export.requests")}</option>
        <option value="daily">{t("usage.export.daily")}</option>
        <option value="savings">{t("usage.export.savings")}</option>
      </select>
      <select
        aria-label={t("usage.export.format")}
        className={selectClass}
        value={format}
        onChange={(e) => setFormat(e.target.value as ExportFormat)}
      >
        <option value="csv">CSV</option>
        <option value="json">JSON</option>
      </select>
      <Button
        variant="outline"
        size="sm"
        className="gap-1"
        onClick={run}
        disabled={busy}
      >
        <Download className="h-4 w-4" />
        {t("usage.export.button")}
      </Button>
    </div>
  );
}
