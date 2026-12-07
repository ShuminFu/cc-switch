import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Copy } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { settingsApi } from "@/lib/api/settings";
import { copyText } from "@/lib/clipboard";
import { extractErrorMessage } from "@/utils/errorUtils";

interface DiagnosticsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

/**
 * Shows the redacted diagnostics report exactly as it will be copied, so the
 * user can review it (provider names may be personal) before sharing it.
 */
export function DiagnosticsDialog({
  open,
  onOpenChange,
}: DiagnosticsDialogProps) {
  const { t } = useTranslation();
  const [report, setReport] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setReport(null);
    settingsApi
      .getDiagnosticsReport()
      .then((text) => {
        if (!cancelled) setReport(text);
      })
      .catch((error) => {
        if (cancelled) return;
        toast.error(t("common.error"), {
          description: extractErrorMessage(error) || String(error),
        });
        onOpenChange(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, onOpenChange, t]);

  const handleCopy = async () => {
    if (report === null) return;
    try {
      await copyText(report);
      toast.success(t("settings.logs.diagnosticsCopied"), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>{t("settings.logs.diagnostics")}</DialogTitle>
          <DialogDescription>
            {t("settings.logs.diagnosticsHint")}
          </DialogDescription>
        </DialogHeader>

        <div className="flex-1 overflow-y-auto px-6 py-4">
          <Textarea
            aria-label={t("settings.logs.diagnostics")}
            className="min-h-[320px] font-mono text-xs"
            readOnly
            value={report ?? t("common.loading")}
          />
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            {t("common.close")}
          </Button>
          <Button onClick={handleCopy} disabled={report === null}>
            <Copy className="mr-2 h-4 w-4" />
            {t("common.copy")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
