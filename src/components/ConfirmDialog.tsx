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
import { AlertTriangle, Info, Loader2 } from "lucide-react";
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
  /**
   * 确认回调。若返回 Promise（或任意 thenable），对话框会在其 settle 前进入
   * pending 状态：禁用两个按钮、忽略重复点击与 Escape/遮罩关闭，防止破坏性操作被重复提交。
   * Promise 的 rejection 在此被吞掉——错误提示由调用方负责。
   */
  onConfirm: (checkboxChecked: boolean) => void | Promise<unknown>;
  onCancel: () => void;
}

const isThenable = (value: unknown): value is PromiseLike<unknown> =>
  typeof value === "object" &&
  value !== null &&
  typeof (value as { then?: unknown }).then === "function";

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
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const { t } = useTranslation();
  const [checkboxChecked, setCheckboxChecked] = useState(
    checkboxDefaultChecked,
  );

  // pending 同时存于 state（驱动渲染）与 ref（同步拦截同一帧内的连续点击）
  const [pending, setPending] = useState(false);
  const pendingRef = useRef(false);
  // 每次进入 pending 递增；关闭对话框时也递增，使过期的 Promise 完成后不再改写状态
  const runIdRef = useRef(0);
  // 部分调用方在成功后直接卸载对话框，Promise settle 时不能再 setState
  const isMountedRef = useRef(false);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (isOpen) {
      setCheckboxChecked(checkboxDefaultChecked);
    }
  }, [isOpen, checkboxDefaultChecked]);

  useEffect(() => {
    if (!isOpen) {
      runIdRef.current += 1;
      pendingRef.current = false;
      setPending(false);
    }
  }, [isOpen]);

  const handleConfirm = () => {
    if (pendingRef.current) return;
    // 未渲染勾选框时不得回传 defaultChecked 残留值
    const result = onConfirm(checkboxLabel ? checkboxChecked : false);
    if (!isThenable(result)) return;

    const runId = ++runIdRef.current;
    pendingRef.current = true;
    setPending(true);
    const done = () => {
      if (runIdRef.current !== runId) return;
      pendingRef.current = false;
      if (isMountedRef.current) {
        setPending(false);
      }
    };
    // 吞掉 rejection：调用方自行负责错误提示，这里只负责恢复按钮状态
    Promise.resolve(result).then(done, done);
  };

  const IconComponent = variant === "info" ? Info : AlertTriangle;
  const iconClass =
    variant === "info" ? "h-5 w-5 text-blue-500" : "h-5 w-5 text-destructive";

  return (
    <Dialog
      open={isOpen}
      onOpenChange={(open) => {
        // pending 期间忽略 Escape / 点击遮罩等关闭请求
        if (!open && !pendingRef.current) {
          onCancel();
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
              disabled={pending}
              className="mt-0.5"
            />
            <span className="text-sm leading-relaxed">{checkboxLabel}</span>
          </label>
        ) : null}
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="outline" onClick={onCancel} disabled={pending}>
            {cancelText || t("common.cancel")}
          </Button>
          <Button
            variant={variant === "info" ? "default" : "destructive"}
            onClick={handleConfirm}
            disabled={pending}
            aria-busy={pending || undefined}
          >
            {pending ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
            ) : null}
            {confirmText || t("common.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
