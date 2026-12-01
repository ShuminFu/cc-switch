import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { settingsApi } from "@/lib/api";
import { doctorApi } from "@/lib/api/doctor";
import { queryKeys } from "@/lib/query/keys";
import { HEALTH_TOOL_NAMES } from "@/lib/health";
import { notifyError } from "@/lib/errors/notify";

/** 诊断包默认文件名：cc-switch-diagnostics-YYYYMMDD-HHMMSS.zip */
export function diagnosticsFileName(now = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  return `cc-switch-diagnostics-${stamp}.zip`;
}

/**
 * 导出已脱敏的诊断包（PLAT-F1）：选择保存位置后由后端打包；
 * 工具版本取自已缓存的探测结果（不重新联网）。
 */
export function useExportDiagnostics() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [isExporting, setIsExporting] = useState(false);

  const exportBundle = useCallback(async (): Promise<boolean> => {
    let path: string | null;
    try {
      path = await settingsApi.saveFileDialog(diagnosticsFileName(), {
        name: "ZIP",
        extensions: ["zip"],
      });
    } catch (error) {
      notifyError(t("doctor.export.failed"), error);
      return false;
    }
    if (!path) return false;
    setIsExporting(true);
    try {
      const tools = HEALTH_TOOL_NAMES.map((name) =>
        queryClient.getQueryData(queryKeys.toolVersion(name)),
      ).filter(Boolean);
      const summary = await doctorApi.exportBundle(
        path,
        tools.length ? tools : null,
      );
      toast.success(t("doctor.export.success"), {
        description: summary.path,
        closeButton: true,
      });
      return true;
    } catch (error) {
      notifyError(t("doctor.export.failed"), error);
      return false;
    } finally {
      setIsExporting(false);
    }
  }, [queryClient, t]);

  return { exportBundle, isExporting };
}
