import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { hermesApi } from "@/lib/api/hermes";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Hermes WebUI 未运行时询问是否启动 dashboard（REF-20：自 App.tsx 拆出） */
export function HermesLaunchDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  return (
    <ConfirmDialog
      isOpen={open}
      title={t("hermes.webui.launchConfirmTitle")}
      message={t("hermes.webui.launchConfirmMessage")}
      confirmText={t("hermes.webui.launchConfirmAction")}
      variant="info"
      onConfirm={() => {
        onClose();
        void (async () => {
          try {
            await hermesApi.launchDashboard();
            toast.success(t("hermes.webui.launching"));
          } catch (error) {
            toast.error(t("hermes.webui.launchFailed"), {
              description: extractErrorMessage(error) || undefined,
            });
          }
        })();
      }}
      onCancel={onClose}
    />
  );
}
