import { useEffect, useRef, useState } from "react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { AlertTriangle, Info } from "lucide-react";
import { useTranslation } from "react-i18next";

interface ConfirmDialogProps {
  isOpen: boolean;
  title: string;
  message: string;
  confirmText?: string;
  cancelText?: string;
  variant?: "destructive" | "info";
  zIndex?: "base" | "nested" | "alert" | "top";
  /** 可选勾选项：提供 label 即显示，勾选状态经 onConfirm 参数回传 */
  checkboxLabel?: string;
  checkboxDefaultChecked?: boolean;
  /** Disables the buttons while the confirmed action is running. */
  pending?: boolean;
  /**
   * If this returns a promise, the confirm button stays disabled and further
   * clicks are ignored until the promise settles. The dialog cannot be
   * cancelled meanwhile.
   */
  onConfirm: (checkboxChecked: boolean) => void | Promise<unknown>;
  onCancel: () => void;
}

export function ConfirmDialog({
  isOpen,
  title,
  message,
  confirmText,
  cancelText,
  variant = "destructive",
  zIndex = "alert",
  checkboxLabel,
  checkboxDefaultChecked = false,
  pending = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const { t } = useTranslation();
  const [checkboxChecked, setCheckboxChecked] = useState(
    checkboxDefaultChecked,
  );
  const [confirming, setConfirming] = useState(false);
  // The ref blocks a second click that arrives before the disabled state renders.
  const confirmingRef = useRef(false);

  useEffect(() => {
    if (isOpen) {
      setCheckboxChecked(checkboxDefaultChecked);
    }
  }, [isOpen, checkboxDefaultChecked]);

  const handleConfirm = () => {
    if (pending || confirmingRef.current) return;
    // 未渲染勾选框时不得回传 defaultChecked 残留值
    const result = onConfirm(checkboxLabel ? checkboxChecked : false);
    if (!(result instanceof Promise)) return;
    confirmingRef.current = true;
    setConfirming(true);
    const settle = () => {
      confirmingRef.current = false;
      setConfirming(false);
    };
    // Both handlers, so a rejected action is not an unhandled rejection.
    result.then(settle, settle);
  };

  // Cancel, Escape and outside clicks wait for a running action: closing
  // would unmount some callers' dialogs (dropping the guard above) and let
  // the late result close whichever confirm is open by then.
  const handleCancel = () => {
    if (pending || confirmingRef.current) return;
    onCancel();
  };

  const IconComponent = variant === "info" ? Info : AlertTriangle;
  const iconClass =
    variant === "info" ? "h-5 w-5 text-blue-500" : "h-5 w-5 text-destructive";

  return (
    <Dialog
      open={isOpen}
      onOpenChange={(open) => {
        if (!open) {
          handleCancel();
        }
      }}
    >
      <DialogContent className="max-w-sm" zIndex={zIndex}>
        <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
            <IconComponent className={iconClass} />
            {title}
          </DialogTitle>
          <DialogDescription className="whitespace-pre-line text-sm leading-relaxed">
            {message}
          </DialogDescription>
        </DialogHeader>
        {checkboxLabel ? (
          <label className="flex cursor-pointer select-none items-start gap-2 px-6 pt-3">
            <Checkbox
              checked={checkboxChecked}
              onCheckedChange={(value) => setCheckboxChecked(value === true)}
              className="mt-0.5"
            />
            <span className="text-sm leading-relaxed">{checkboxLabel}</span>
          </label>
        ) : null}
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button
            variant="outline"
            disabled={pending || confirming}
            onClick={handleCancel}
          >
            {cancelText || t("common.cancel")}
          </Button>
          <Button
            variant={variant === "info" ? "default" : "destructive"}
            disabled={pending || confirming}
            onClick={handleConfirm}
          >
            {confirmText || t("common.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
