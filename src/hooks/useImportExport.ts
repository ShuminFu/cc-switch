import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { extractErrorMessage } from "@/utils/errorUtils";
import { settingsApi } from "@/lib/api";
import { syncCurrentProvidersLiveSafe } from "@/utils/postChangeSync";

export type ImportStatus =
  | "idle"
  | "importing"
  | "success"
  | "partial-success"
  | "error";

export interface UseImportExportOptions {
  onImportSuccess?: () => void | Promise<void>;
}

export interface UseImportExportResult {
  selectedFile: string;
  status: ImportStatus;
  errorMessage: string | null;
  backupId: string | null;
  isImporting: boolean;
  selectImportFile: () => Promise<void>;
  clearSelection: () => void;
  /** CCS-068: `keepUsageHistory` defaults to keeping this device's usage. */
  importConfig: (keepUsageHistory?: boolean) => Promise<void>;
  exportConfig: () => Promise<void>;
  resetStatus: () => void;
}

export function useImportExport(
  options: UseImportExportOptions = {},
): UseImportExportResult {
  const { t } = useTranslation();
  const { onImportSuccess } = options;

  const [selectedFile, setSelectedFile] = useState("");
  const [status, setStatus] = useState<ImportStatus>("idle");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [backupId, setBackupId] = useState<string | null>(null);
  const [isImporting, setIsImporting] = useState(false);

  const clearSelection = useCallback(() => {
    setSelectedFile("");
    setStatus("idle");
    setErrorMessage(null);
    setBackupId(null);
  }, []);

  const selectImportFile = useCallback(async () => {
    try {
      const filePath = await settingsApi.openFileDialog();
      if (filePath) {
        setSelectedFile(filePath);
        setStatus("idle");
        setErrorMessage(null);
      }
    } catch (error) {
      console.error("[useImportExport] Failed to open file dialog", error);
      toast.error(
        t("settings.selectFileFailed", {
          defaultValue: "Please choose a valid SQL backup file",
        }),
      );
    }
  }, [t]);

  const importConfig = useCallback(
    async (keepUsageHistory = true) => {
      if (!selectedFile) {
        toast.error(
          t("settings.selectFileFailed", {
            defaultValue: "Please choose a valid SQL backup file",
          }),
        );
        return;
      }

      if (isImporting) return;

      setIsImporting(true);
      setStatus("importing");
      setErrorMessage(null);

      try {
        const result = await settingsApi.importConfigFromFile(
          selectedFile,
          keepUsageHistory,
        );
        if (!result.success) {
          setStatus("error");
          const message =
            result.message ||
            t("settings.configCorrupted", {
              defaultValue: "SQL file may be corrupted or invalid",
            });
          setErrorMessage(message);
          toast.error(message);
          return;
        }

        setBackupId(result.backupId ?? null);
        // 导入成功后立即触发外部刷新（与 live 同步结果解耦）
        // - 避免 sync 失败时 UI 不刷新
        // - 避免依赖 setTimeout（组件卸载会取消）
        void onImportSuccess?.();

        const syncResult = await syncCurrentProvidersLiveSafe();
        if (syncResult.ok) {
          setStatus("success");
          toast.success(
            t("settings.importSuccess", {
              defaultValue: "Import Successful!",
            }),
            { closeButton: true },
          );
        } else {
          console.error(
            "[useImportExport] Failed to sync live config",
            syncResult.error,
          );
          setStatus("partial-success");
          toast.warning(
            t("settings.importPartialSuccess", {
              defaultValue:
                "Config imported, but failed to sync to the current provider.",
            }),
          );
        }
      } catch (error) {
        console.error("[useImportExport] Failed to import config", error);
        setStatus("error");
        const message =
          error instanceof Error ? error.message : String(error ?? "");
        setErrorMessage(message);
        toast.error(
          t("settings.importFailedError", {
            defaultValue: "Import config failed: {{message}}",
            message,
          }),
        );
      } finally {
        setIsImporting(false);
      }
    },
    [isImporting, onImportSuccess, selectedFile, t],
  );

  const exportConfig = useCallback(async () => {
    try {
      const now = new Date();
      const stamp = `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, "0")}${String(now.getDate()).padStart(2, "0")}_${String(now.getHours()).padStart(2, "0")}${String(now.getMinutes()).padStart(2, "0")}${String(now.getSeconds()).padStart(2, "0")}`;
      const defaultName = `cc-switch-export-${stamp}.sql`;
      const destination = await settingsApi.saveFileDialog(defaultName);
      // Cancelling the native dialog is not an error (FE-UI-08).
      if (!destination) return;

      const result = await settingsApi.exportConfigToFile(destination);
      if (result.success) {
        const displayPath = result.filePath ?? destination;
        toast.success(
          t("settings.configExported", {
            defaultValue: "Config exported to:",
          }) + `\n${displayPath}`,
          { closeButton: true },
        );
      } else {
        toast.error(
          t("settings.exportFailed", {
            defaultValue: "Export failed",
          }) + (result.message ? `: ${result.message}` : ""),
        );
      }
    } catch (error) {
      console.error("[useImportExport] Failed to export config", error);
      // The translations are a bare prefix ("Export config failed:"), so the
      // detail is appended rather than interpolated.
      const detail = extractErrorMessage(error);
      toast.error(
        t("settings.exportFailedError", {
          defaultValue: "Export config failed:",
        }) + (detail ? ` ${detail}` : ""),
      );
    }
  }, [t]);

  const resetStatus = useCallback(() => {
    setStatus("idle");
    setErrorMessage(null);
    setBackupId(null);
  }, []);

  return {
    selectedFile,
    status,
    errorMessage,
    backupId,
    isImporting,
    selectImportFile,
    clearSelection,
    importConfig,
    exportConfig,
    resetStatus,
  };
}
