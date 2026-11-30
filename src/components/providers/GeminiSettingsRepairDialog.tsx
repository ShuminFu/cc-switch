import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { AlertTriangle } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { settingsApi } from "@/lib/api";
import type { GeminiSettingsDiagnosis } from "@/lib/api/settings";
import { useGeminiSettingsRepairRequests } from "@/lib/geminiSettingsRepair";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * "Fix or reset" dialog for an unparseable `~/.gemini/settings.json`
 * (CCS-411). Shows the parse error with its line/column and offers to open
 * the file's folder, to reset the file to `{}` after backing it up, or to
 * cancel. Opened by `requestGeminiSettingsRepair()`.
 */
export function GeminiSettingsRepairDialog() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [diagnosis, setDiagnosis] = useState<GeminiSettingsDiagnosis | null>(
    null,
  );
  const [loadError, setLoadError] = useState<string | null>(null);
  const [resetting, setResetting] = useState(false);

  const handleRequest = useCallback(() => {
    setOpen(true);
    setDiagnosis(null);
    setLoadError(null);
    settingsApi
      .diagnoseGeminiSettings()
      .then(setDiagnosis)
      .catch((error: unknown) => setLoadError(extractErrorMessage(error)));
  }, []);
  useGeminiSettingsRepairRequests(handleRequest);

  const handleOpenFolder = async () => {
    try {
      await settingsApi.openConfigFolder("gemini");
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const handleReset = async () => {
    setResetting(true);
    try {
      const backup = await settingsApi.resetGeminiSettings();
      toast.success(
        backup
          ? t("geminiConfig.settingsRepair.resetDoneWithBackup", {
              path: backup,
            })
          : t("geminiConfig.settingsRepair.resetDone"),
        { duration: 8000 },
      );
      setOpen(false);
    } catch (error) {
      toast.error(
        t("geminiConfig.settingsRepair.resetFailed", {
          error: extractErrorMessage(error),
        }),
      );
    } finally {
      setResetting(false);
    }
  };

  const position =
    diagnosis?.line != null
      ? t("geminiConfig.settingsRepair.position", {
          line: diagnosis.line,
          column: diagnosis.column ?? "?",
        })
      : null;

  return (
    <Dialog open={open} onOpenChange={(next) => !next && setOpen(false)}>
      <DialogContent className="max-w-lg" zIndex="alert">
        <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
            <AlertTriangle className="h-5 w-5 text-destructive" />
            {t("geminiConfig.settingsRepair.title")}
          </DialogTitle>
          <DialogDescription className="whitespace-pre-line text-sm leading-relaxed">
            {t("geminiConfig.settingsRepair.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-2 px-6 pt-3 text-sm">
          {diagnosis && (
            <p className="break-all font-mono text-xs text-muted-foreground">
              {diagnosis.path}
            </p>
          )}
          {diagnosis && !diagnosis.valid && (
            <div
              className="rounded-md border border-destructive/40 bg-destructive/10 p-3"
              data-testid="gemini-settings-parse-error"
            >
              {position && <p className="font-medium">{position}</p>}
              <pre className="mt-1 max-h-40 overflow-auto whitespace-pre-wrap break-words font-mono text-xs">
                {diagnosis.message}
              </pre>
            </div>
          )}
          {diagnosis?.valid && (
            <p className="text-muted-foreground">
              {t("geminiConfig.settingsRepair.nowValid")}
            </p>
          )}
          {loadError && <p className="text-destructive">{loadError}</p>}
          <p className="text-muted-foreground">
            {t("geminiConfig.settingsRepair.resetHint")}
          </p>
        </div>
        <DialogFooter className="flex flex-wrap gap-2 border-t-0 bg-transparent pt-4">
          <Button variant="outline" onClick={() => setOpen(false)}>
            {t("common.cancel")}
          </Button>
          <Button variant="outline" onClick={handleOpenFolder}>
            {t("geminiConfig.settingsRepair.openLocation")}
          </Button>
          <Button
            variant="destructive"
            onClick={handleReset}
            disabled={resetting}
          >
            {t("geminiConfig.settingsRepair.reset")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
