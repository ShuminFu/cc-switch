import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useLeaveGuard } from "@/hooks/useAppNavigation";

interface ConfirmDiscardOptions {
  /** Also ask before back, Escape, the toolbar or Settings leave the view. */
  guardNavigation?: boolean;
  title?: string;
  message?: string;
  confirmText?: string;
  cancelText?: string;
}

/**
 * Asks before unsaved edits are thrown away: `confirmDiscard(action)` runs
 * `action` at once while `isDirty` is false, otherwise only after the user
 * picks Discard in the returned `confirmDialog`.
 */
export function useConfirmDiscard(
  isDirty: boolean,
  options: ConfirmDiscardOptions = {},
) {
  const { t } = useTranslation();
  const [pendingAction, setPendingAction] = useState<(() => void) | null>(null);

  const confirmDiscard = useCallback(
    (action: () => void) => {
      if (isDirty) {
        setPendingAction(() => action);
      } else {
        action();
      }
    },
    [isDirty],
  );

  const cancelDiscard = useCallback(() => setPendingAction(null), []);

  useLeaveGuard(Boolean(options.guardNavigation) && isDirty, confirmDiscard);

  const confirmDialog = (
    <ConfirmDialog
      isOpen={pendingAction !== null}
      zIndex="top"
      title={options.title ?? t("common.discardChangesTitle")}
      message={options.message ?? t("common.discardChangesMessage")}
      confirmText={options.confirmText ?? t("common.discardChanges")}
      cancelText={options.cancelText ?? t("common.keepEditing")}
      onConfirm={() => {
        setPendingAction(null);
        pendingAction?.();
      }}
      onCancel={cancelDiscard}
    />
  );

  return { confirmDiscard, cancelDiscard, confirmDialog };
}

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
  const { confirmDiscard, cancelDiscard, confirmDialog } = useConfirmDiscard(
    isDirty,
    {
      title: t("provider.discardChangesTitle", {
        defaultValue: "Discard changes?",
      }),
      message: t("provider.discardChangesMessage", {
        defaultValue:
          "This provider form has unsaved changes. Closing it will discard them.",
      }),
      confirmText: t("provider.discardChanges", { defaultValue: "Discard" }),
      cancelText: t("provider.keepEditing", { defaultValue: "Keep editing" }),
    },
  );

  // A closed panel unmounts its form, so the next open starts pristine.
  useEffect(() => {
    if (!open) {
      setIsDirty(false);
      cancelDiscard();
    }
  }, [open, cancelDiscard]);

  const requestClose = useCallback(
    () => confirmDiscard(() => onOpenChange(false)),
    [confirmDiscard, onOpenChange],
  );

  return { markDirty: setIsDirty, requestClose, confirmDialog };
}
