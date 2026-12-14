import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "@/components/ConfirmDialog";

/**
 * Guards closing a provider form panel: once the form reports it is dirty,
 * Escape / back asks for confirmation instead of discarding the edits.
 */
export function useDiscardChangesGuard(
  open: boolean,
  onOpenChange: (open: boolean) => void,
) {
  const { t } = useTranslation();
  const [isDirty, setIsDirty] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);

  // A closed panel unmounts its form, so the next open starts pristine.
  useEffect(() => {
    if (!open) {
      setIsDirty(false);
      setConfirmOpen(false);
    }
  }, [open]);

  const requestClose = useCallback(() => {
    if (isDirty) {
      setConfirmOpen(true);
    } else {
      onOpenChange(false);
    }
  }, [isDirty, onOpenChange]);

  const confirmDialog = (
    <ConfirmDialog
      isOpen={confirmOpen}
      zIndex="top"
      title={t("provider.discardChangesTitle", {
        defaultValue: "Discard changes?",
      })}
      message={t("provider.discardChangesMessage", {
        defaultValue:
          "This provider form has unsaved changes. Closing it will discard them.",
      })}
      confirmText={t("provider.discardChanges", { defaultValue: "Discard" })}
      cancelText={t("provider.keepEditing", { defaultValue: "Keep editing" })}
      onConfirm={() => {
        setConfirmOpen(false);
        onOpenChange(false);
      }}
      onCancel={() => setConfirmOpen(false)}
    />
  );

  return { markDirty: setIsDirty, requestClose, confirmDialog };
}
