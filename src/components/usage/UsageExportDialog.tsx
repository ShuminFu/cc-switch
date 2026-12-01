import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, Loader2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Checkbox } from "@/components/ui/checkbox";
import { Label } from "@/components/ui/label";
import { settingsApi } from "@/lib/api/settings";
import {
  usageInsightsApi,
  type UsageExportDataset,
  type UsageExportFormat,
  type UsageScope,
} from "@/lib/api/usageInsights";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";

interface UsageExportDialogProps {
  /** Current dashboard filters and range, resolved when the export runs. */
  getScope: () => UsageScope;
}

/** Default file name, e.g. `cc-switch-usage-requests-2026-12-01.csv`. */
export function usageExportFileName(
  dataset: UsageExportDataset,
  format: UsageExportFormat,
  now: Date = new Date(),
): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  const day = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  return `cc-switch-usage-${dataset}-${day}.${format}`;
}

function Choice<T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (next: T) => void;
}) {
  return (
    <div className="flex gap-1 rounded-lg border border-border/50 bg-muted/30 p-1">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          aria-pressed={value === o.value}
          onClick={() => onChange(o.value)}
          className={cn(
            "flex-1 rounded-md px-3 py-1.5 text-xs transition-colors",
            value === o.value
              ? "bg-background text-primary shadow-sm"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** CSV / JSON export of the usage rows in the current dashboard scope (USE-F1). */
export function UsageExportDialog({ getScope }: UsageExportDialogProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [format, setFormat] = useState<UsageExportFormat>("csv");
  const [dataset, setDataset] = useState<UsageExportDataset>("requests");
  const [includeSuperseded, setIncludeSuperseded] = useState(false);
  const [busy, setBusy] = useState(false);

  const runExport = async () => {
    setBusy(true);
    try {
      const filePath = await settingsApi.saveFileDialog(
        usageExportFileName(dataset, format),
        {
          name: format === "csv" ? "CSV" : "JSON",
          extensions: [format],
        },
      );
      if (!filePath) return;
      const result = await usageInsightsApi.exportUsage({
        format,
        dataset,
        scope: getScope(),
        includeSuperseded: dataset === "requests" && includeSuperseded,
        filePath,
      });
      toast.success(
        t("usageInsights.export.done", {
          count: result.rows,
          path: result.filePath,
        }),
      );
      setOpen(false);
    } catch (error) {
      toast.error(
        extractErrorMessage(error) || t("usageInsights.export.failed"),
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="h-9 gap-1.5 text-xs"
        onClick={() => setOpen(true)}
        title={t("usageInsights.export.button")}
      >
        <Download className="h-3.5 w-3.5" />
        {t("usageInsights.export.button")}
      </Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle>{t("usageInsights.export.title")}</DialogTitle>
            <DialogDescription>
              {t("usageInsights.export.description")}
            </DialogDescription>
          </DialogHeader>
          <div className="space-y-4 py-2">
            <div className="space-y-1.5">
              <Label className="text-xs">
                {t("usageInsights.export.dataset")}
              </Label>
              <Choice
                value={dataset}
                onChange={setDataset}
                options={[
                  {
                    value: "requests",
                    label: t("usageInsights.export.datasetRequests"),
                  },
                  {
                    value: "daily",
                    label: t("usageInsights.export.datasetDaily"),
                  },
                ]}
              />
              <p className="text-[11px] text-muted-foreground">
                {dataset === "requests"
                  ? t("usageInsights.export.requestsHint")
                  : t("usageInsights.export.dailyHint")}
              </p>
            </div>
            <div className="space-y-1.5">
              <Label className="text-xs">
                {t("usageInsights.export.format")}
              </Label>
              <Choice
                value={format}
                onChange={setFormat}
                options={[
                  { value: "csv", label: "CSV" },
                  { value: "json", label: "JSON" },
                ]}
              />
            </div>
            {dataset === "requests" && (
              <label className="flex items-start gap-2 text-xs">
                <Checkbox
                  checked={includeSuperseded}
                  onCheckedChange={(v) => setIncludeSuperseded(v === true)}
                  aria-label={t("usageInsights.export.includeSuperseded")}
                />
                <span>
                  {t("usageInsights.export.includeSuperseded")}
                  <span className="block text-[11px] text-muted-foreground">
                    {t("usageInsights.export.includeSupersededHint")}
                  </span>
                </span>
              </label>
            )}
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => setOpen(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button type="button" onClick={runExport} disabled={busy}>
              {busy && <Loader2 className="mr-1.5 h-4 w-4 animate-spin" />}
              {t("usageInsights.export.save")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
