import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { FileArchive, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { diagnosticsApi } from "@/lib/api/diagnostics";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * Settings → About: export a redacted diagnostics bundle (CCS-1047).
 * Loaded lazily with the `diagnostics` feature locale.
 */
export function DiagnosticsCard() {
  const { t } = useTranslation();
  const [exporting, setExporting] = useState(false);

  const handleExport = useCallback(async () => {
    setExporting(true);
    try {
      const result = await diagnosticsApi.exportBundle();
      if (result) {
        toast.success(
          t("diagnostics.exported", {
            path: result.path,
            files: result.files.length,
          }),
          { closeButton: true },
        );
      }
    } catch (error) {
      toast.error(
        t("diagnostics.exportFailed", { error: extractErrorMessage(error) }),
      );
    } finally {
      setExporting(false);
    }
  }, [t]);

  return (
    <div className="rounded-xl border border-border bg-gradient-to-br from-card/80 to-card/40 p-4 shadow-sm">
      <div className="flex items-start justify-between gap-4">
        <div className="space-y-1">
          <h4 className="text-sm font-medium">{t("diagnostics.title")}</h4>
          <p className="text-xs text-muted-foreground">
            {t("diagnostics.description")}
          </p>
        </div>
        <Button
          size="sm"
          variant="outline"
          onClick={handleExport}
          disabled={exporting}
          className="h-8 shrink-0 gap-1.5 text-xs"
        >
          {exporting ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : (
            <FileArchive className="h-3.5 w-3.5" aria-hidden="true" />
          )}
          {exporting ? t("diagnostics.exporting") : t("diagnostics.export")}
        </Button>
      </div>
    </div>
  );
}
