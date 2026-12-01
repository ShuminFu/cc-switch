import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { settingsApi } from "@/lib/api";
import { syncCurrentProvidersLiveSafe } from "@/utils/postChangeSync";
import { logger } from "@/lib/log";

export type ImportStatus =
  | "idle"
  | "importing"
  | "success"
  | "partial-success"
  | "error";

export interface UseImportExportOptions {
  onImportSuccess?: () => void | Promise<void>;
}

/**
 * SEC-12: the selected export is encrypted; the UI asks for its passphrase.
 * `wrong` = the last passphrase tried did not decrypt it.
 */
export type PassphrasePrompt = "required" | "wrong" | null;

export interface UseImportExportResult {
  selectedFile: string;
  status: ImportStatus;
  errorMessage: string | null;
  backupId: string | null;
  isImporting: boolean;
  passphrasePrompt: PassphrasePrompt;
  selectImportFile: () => Promise<void>;
  clearSelection: () => void;
  importConfig: () => Promise<void>;
  /** Import again with the passphrase the user entered (SEC-12). */
  submitImportPassphrase: (passphrase: string) => Promise<void>;
  cancelImportPassphrase: () => void;
  /** A non-empty `passphrase` encrypts the export (SEC-12). */
  exportConfig: (passphrase?: string) => Promise<void>;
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
  const [passphrasePrompt, setPassphrasePrompt] =
    useState<PassphrasePrompt>(null);

  const clearSelection = useCallback(() => {
    setSelectedFile("");
    setStatus("idle");
    setErrorMessage(null);
    setBackupId(null);
    setPassphrasePrompt(null);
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
      logger.error("[useImportExport] Failed to open file dialog", error);
      toast.error(t("settings.selectFileFailed"));
    }
  }, [t]);

  const runImport = useCallback(
    async (passphrase?: string) => {
      if (!selectedFile) {
        toast.error(t("settings.selectFileFailed"));
        return;
      }

      if (isImporting) return;

      setIsImporting(true);
      setStatus("importing");
      setErrorMessage(null);

      try {
        const result = passphrase
          ? await settingsApi.importConfigFromFile(selectedFile, passphrase)
          : await settingsApi.importConfigFromFile(selectedFile);
        // SEC-12: an encrypted export; ask for (another) passphrase
        if (
          !result.success &&
          (result.passphraseRequired || result.wrongPassphrase)
        ) {
          setStatus("idle");
          setPassphrasePrompt(result.wrongPassphrase ? "wrong" : "required");
          return;
        }
        setPassphrasePrompt(null);
        if (!result.success) {
          setStatus("error");
          const message = result.message || t("settings.configCorrupted");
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
          toast.success(t("settings.importSuccess"), { closeButton: true });
        } else {
          logger.error(
            "[useImportExport] Failed to sync live config",
            syncResult.error,
          );
          setStatus("partial-success");
          toast.warning(t("settings.importPartialSuccess"));
        }
      } catch (error) {
        logger.error("[useImportExport] Failed to import config", error);
        setStatus("error");
        const message =
          error instanceof Error ? error.message : String(error ?? "");
        setErrorMessage(message);
        toast.error(
          t("settings.importFailedError", {
            message,
          }),
        );
      } finally {
        setIsImporting(false);
      }
    },
    [isImporting, onImportSuccess, selectedFile, t],
  );

  const importConfig = useCallback(() => runImport(), [runImport]);

  const submitImportPassphrase = useCallback(
    (passphrase: string) => runImport(passphrase),
    [runImport],
  );

  const cancelImportPassphrase = useCallback(() => {
    setPassphrasePrompt(null);
  }, []);

  const exportConfig = useCallback(
    async (passphraseArg?: string) => {
      // Used directly as an onClick handler, the argument is the click event.
      const passphrase =
        typeof passphraseArg === "string" && passphraseArg
          ? passphraseArg
          : undefined;
      try {
        const now = new Date();
        const stamp = `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, "0")}${String(now.getDate()).padStart(2, "0")}_${String(now.getHours()).padStart(2, "0")}${String(now.getMinutes()).padStart(2, "0")}${String(now.getSeconds()).padStart(2, "0")}`;
        const defaultName = `cc-switch-export-${stamp}.sql`;
        const destination = await settingsApi.saveFileDialog(defaultName);
        // UX-05: cancelling the save dialog is a choice, not an error
        if (!destination) return;

        const result = passphrase
          ? await settingsApi.exportConfigToFile(destination, passphrase)
          : await settingsApi.exportConfigToFile(destination);
        if (result.success) {
          const displayPath = result.filePath ?? destination;
          toast.success(t("settings.configExported") + `\n${displayPath}`, {
            closeButton: true,
          });
        } else {
          toast.error(
            t("settings.exportFailed") +
              (result.message ? `: ${result.message}` : ""),
          );
        }
      } catch (error) {
        logger.error("[useImportExport] Failed to export config", error);
        toast.error(
          t("settings.exportFailedError", {
            message:
              error instanceof Error ? error.message : String(error ?? ""),
          }),
        );
      }
    },
    [t],
  );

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
    passphrasePrompt,
    selectImportFile,
    clearSelection,
    importConfig,
    submitImportPassphrase,
    cancelImportPassphrase,
    exportConfig,
    resetStatus,
  };
}
