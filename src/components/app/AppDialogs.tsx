import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { hermesApi } from "@/lib/api/hermes";
import type { ProviderConfirmAction } from "@/hooks/useProviderPageActions";
import { extractErrorMessage } from "@/utils/errorUtils";

/** REF-14: confirmation for deleting a provider / removing it from the live config. */
export function ProviderConfirmDialog({
  confirmAction,
  onConfirm,
  onCancel,
}: {
  confirmAction: ProviderConfirmAction | null;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const isRemove = confirmAction?.action === "remove";
  const name = confirmAction?.provider.name;
  return (
    <ConfirmDialog
      isOpen={Boolean(confirmAction)}
      title={
        isRemove ? t("confirm.removeProvider") : t("confirm.deleteProvider")
      }
      message={
        confirmAction
          ? isRemove
            ? t("confirm.removeProviderMessage", { name })
            : t("confirm.deleteProviderMessage", { name })
          : ""
      }
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}

/** REF-14: offer to launch the Hermes dashboard when its web UI is not running. */
export function HermesDashboardLaunchDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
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
        onOpenChange(false);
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
      onCancel={() => onOpenChange(false)}
    />
  );
}
