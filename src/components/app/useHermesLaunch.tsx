import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { hermesApi } from "@/lib/api/hermes";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * Opens the Hermes web UI; when its dashboard is offline, asks to launch
 * it first. Returns the opener and the confirm dialog to render.
 */
export function useHermesLaunch() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const openHermesWebUI = useOpenHermesWebUI(() => setOpen(true));

  const dialog = (
    <ConfirmDialog
      isOpen={open}
      title={t("hermes.webui.launchConfirmTitle")}
      message={t("hermes.webui.launchConfirmMessage")}
      confirmText={t("hermes.webui.launchConfirmAction")}
      variant="info"
      onConfirm={() => {
        setOpen(false);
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
      onCancel={() => setOpen(false)}
    />
  );

  return { openHermesWebUI, dialog };
}
