import { Fragment, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, Loader2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { usageApi } from "@/lib/api/usage";
import { resolveUsageRange } from "@/lib/usageRange";
import type {
  AppTypeFilter,
  UsageExportFormat,
  UsageExportKind,
  UsageRangeSelection,
} from "@/types/usage";

interface UsageExportMenuProps {
  range: UsageRangeSelection;
  appType: AppTypeFilter;
  providerName?: string;
  model?: string;
  /** Only requests made with this inbound API key (CCS-1309). */
  inboundKeyId?: string;
}

const OPTIONS: {
  kind: UsageExportKind;
  format: UsageExportFormat;
  labelKey: string;
}[] = [
  { kind: "requests", format: "csv", labelKey: "usage.export.requestsCsv" },
  { kind: "requests", format: "json", labelKey: "usage.export.requestsJson" },
  {
    kind: "monthlyReport",
    format: "csv",
    labelKey: "usage.export.monthlyCsv",
  },
  {
    kind: "monthlyReport",
    format: "json",
    labelKey: "usage.export.monthlyJson",
  },
];

/**
 * Export the dashboard's current selection (range, app, provider, model) as
 * request logs or a monthly cost report (CCS-737). The backend asks for the
 * destination and streams the file off the UI thread.
 */
export function UsageExportMenu({
  range,
  appType,
  providerName,
  model,
  inboundKeyId,
}: UsageExportMenuProps) {
  const { t } = useTranslation();
  const [exporting, setExporting] = useState(false);

  const runExport = async (
    kind: UsageExportKind,
    format: UsageExportFormat,
  ) => {
    if (exporting) return;
    setExporting(true);
    const toastId = toast.loading(t("usage.export.exporting"));
    try {
      const { startDate, endDate } = resolveUsageRange(range);
      const result = await usageApi.exportUsage(kind, format, {
        appType: appType === "all" ? undefined : appType,
        providerName,
        model,
        startDate,
        endDate,
        inboundKeyId,
      });
      if (result) {
        toast.success(
          t("usage.export.success", { count: result.rows, path: result.path }),
          { id: toastId },
        );
      } else {
        toast.dismiss(toastId);
      }
    } catch (error) {
      toast.error(t("usage.export.failed", { error: String(error) }), {
        id: toastId,
      });
    } finally {
      setExporting(false);
    }
  };

  const label = t("usage.export.button");
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="outline"
          size="sm"
          className="h-9 gap-2 text-xs"
          disabled={exporting}
          title={label}
          aria-label={label}
        >
          {exporting ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <Download className="h-3.5 w-3.5" />
          )}
          {label}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {OPTIONS.map((option, index) => (
          <Fragment key={`${option.kind}-${option.format}`}>
            {index === 2 && <DropdownMenuSeparator />}
            <DropdownMenuItem
              onSelect={() => void runExport(option.kind, option.format)}
            >
              {t(option.labelKey)}
            </DropdownMenuItem>
          </Fragment>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
