import { useCallback, useEffect, useRef, useState } from "react";
import type { ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import type { ConfirmDialog } from "@/components/ConfirmDialog";

type ConfirmDialogProps = ComponentProps<typeof ConfirmDialog>;

/**
 * Guards closing an editor panel that holds unsaved edits.
 *
 * Wire `setDirty` to the form's dirty reports and every close affordance
 * (back button, Escape, Cancel) to `requestClose`, and render
 * `<ConfirmDialog {...confirmDialogProps} />`. A clean form closes at once; a
 * dirty one asks first. Close directly (not via `requestClose`) after a
 * successful save.
 */
export function useDiscardChangesGuard(onClose: () => void): {
  requestClose: () => void;
  setDirty: (dirty: boolean) => void;
  confirmDialogProps: ConfirmDialogProps;
} {
  const { t } = useTranslation();
  const dirtyRef = useRef(false);
  const [isConfirmOpen, setIsConfirmOpen] = useState(false);

  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  const setDirty = useCallback((dirty: boolean) => {
    dirtyRef.current = dirty;
  }, []);

  const requestClose = useCallback(() => {
    if (dirtyRef.current) {
      setIsConfirmOpen(true);
      return;
    }
    onCloseRef.current();
  }, []);

  const handleConfirm = useCallback(() => {
    setIsConfirmOpen(false);
    dirtyRef.current = false;
    onCloseRef.current();
  }, []);

  const handleCancel = useCallback(() => {
    setIsConfirmOpen(false);
  }, []);

  return {
    requestClose,
    setDirty,
    confirmDialogProps: {
      isOpen: isConfirmOpen,
      variant: "destructive",
      zIndex: "top",
      title: t("provider.discardChangesTitle"),
      message: t("provider.discardChangesMessage"),
      confirmText: t("provider.discardChangesConfirm"),
      onConfirm: handleConfirm,
      onCancel: handleCancel,
    },
  };
}
