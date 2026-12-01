import React from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import { ArrowLeft } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import {
  isWindows,
  isLinux,
  DRAG_REGION_ATTR,
  DRAG_REGION_STYLE,
} from "@/lib/platform";
import { isTextEditableTarget } from "@/utils/domUtils";
import { cn } from "@/lib/utils";

export interface FullScreenPanelFooterApi {
  /** Close through the unsaved-changes guard (same path as Esc / Back). */
  requestClose: () => void;
}

interface FullScreenPanelProps {
  isOpen: boolean;
  title: string;
  onClose: () => void;
  children: React.ReactNode;
  /**
   * Footer content. Pass a function to receive `requestClose`, so a footer
   * "Cancel" button goes through the same unsaved-changes guard as Esc / Back.
   */
  footer?:
    | React.ReactNode
    | ((api: FullScreenPanelFooterApi) => React.ReactNode);
  /**
   * 覆盖内容区滚动容器的内边距/间距类。默认 `px-6 py-6 space-y-6`。
   * 通过 `cn`(twMerge) 合并，传入如 `pt-3` 只覆盖顶部内边距，其余保持默认。
   */
  contentClassName?: string;
  /** Screen-reader description of the panel; a generic hint is used when omitted. */
  description?: string;
  /**
   * UX-02: when true, Esc / Back / footer cancel ask before discarding edits
   * (wire to react-hook-form `formState.isDirty` or an equivalent check).
   */
  isDirty?: boolean;
}

const DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px - match App.tsx
const HEADER_HEIGHT = 64; // px - match App.tsx

/**
 * Reusable full-screen panel, built on the Radix Dialog primitive (A11Y-03):
 * role="dialog" + aria-modal, labelled by its title, focus trapped while open
 * and restored on close.
 *
 * UX-03: Radix keeps a layer stack, so with nested panels only the topmost
 * one reacts to Esc, and its scroll lock is ref-counted (closing an inner
 * panel does not unlock the page behind the outer one).
 */
export const FullScreenPanel: React.FC<FullScreenPanelProps> = ({
  isOpen,
  title,
  onClose,
  children,
  footer,
  contentClassName,
  description,
  isDirty = false,
}) => {
  const { t } = useTranslation();
  const [confirmDiscard, setConfirmDiscard] = React.useState(false);
  // Radix only restores focus to a <Dialog.Trigger>; panels are opened by
  // arbitrary buttons, so remember whatever had focus when we opened.
  const returnFocusRef = React.useRef<HTMLElement | null>(null);

  React.useEffect(() => {
    if (!isOpen) setConfirmDiscard(false);
  }, [isOpen]);

  const requestClose = React.useCallback(() => {
    if (isDirty) {
      setConfirmDiscard(true);
      return;
    }
    onClose();
  }, [isDirty, onClose]);

  const renderedFooter =
    typeof footer === "function" ? footer({ requestClose }) : footer;

  return (
    <DialogPrimitive.Root
      open={isOpen}
      onOpenChange={(open) => {
        if (!open) requestClose();
      }}
    >
      <AnimatePresence>
        {isOpen && (
          <DialogPrimitive.Portal forceMount>
            {/* The overlay carries Radix's (ref-counted) scroll lock. */}
            <DialogPrimitive.Overlay
              forceMount
              className="fixed inset-0 z-[60]"
              style={{ backgroundColor: "hsl(var(--background))" }}
            />
            <DialogPrimitive.Content
              forceMount
              asChild
              aria-modal="true"
              onOpenAutoFocus={() => {
                const active = document.activeElement;
                returnFocusRef.current =
                  active instanceof HTMLElement && active !== document.body
                    ? active
                    : null;
              }}
              onCloseAutoFocus={(event) => {
                event.preventDefault();
                const target = returnFocusRef.current;
                returnFocusRef.current = null;
                if (target?.isConnected) target.focus();
              }}
              onEscapeKeyDown={(event) => {
                // 让输入框自己处理 ESC（比如清空、失焦等）
                if (isTextEditableTarget(event.target)) {
                  event.preventDefault();
                }
              }}
              // 全屏面板没有「外部」可点；toast 等外部元素的点击/聚焦不得关闭面板
              onInteractOutside={(event) => event.preventDefault()}
            >
              <motion.div
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.2 }}
                className="fixed inset-0 z-[60] flex flex-col outline-none"
                style={{ backgroundColor: "hsl(var(--background))" }}
                data-testid="full-screen-panel"
              >
                {/* Drag region - match App.tsx. Linux 上 DRAG_BAR_HEIGHT=0，
                    直接跳过整个元素；macOS 保留 28px 拖拽占位。 */}
                {DRAG_BAR_HEIGHT > 0 && (
                  <div
                    data-tauri-drag-region
                    style={
                      {
                        WebkitAppRegion: "drag",
                        height: DRAG_BAR_HEIGHT,
                      } as React.CSSProperties
                    }
                  />
                )}

                {/* Header - match App.tsx */}
                <div
                  className="shrink-0 flex items-center"
                  {...DRAG_REGION_ATTR}
                  style={
                    {
                      ...DRAG_REGION_STYLE,
                      backgroundColor: "hsl(var(--background))",
                      height: HEADER_HEIGHT,
                    } as React.CSSProperties
                  }
                >
                  <div
                    className="px-6 w-full flex items-center gap-4"
                    {...DRAG_REGION_ATTR}
                    style={DRAG_REGION_STYLE}
                  >
                    <Button
                      aria-label={t("a11y.back")}
                      type="button"
                      variant="outline"
                      size="icon"
                      onClick={requestClose}
                      className="rounded-lg select-none"
                      style={
                        { WebkitAppRegion: "no-drag" } as React.CSSProperties
                      }
                    >
                      <ArrowLeft className="h-4 w-4" />
                    </Button>
                    <DialogPrimitive.Title className="text-lg font-semibold text-foreground select-none">
                      {title}
                    </DialogPrimitive.Title>
                    <DialogPrimitive.Description className="sr-only">
                      {description ?? t("a11y.fullScreenPanelDescription")}
                    </DialogPrimitive.Description>
                  </div>
                </div>

                {/* Content */}
                <div className="flex-1 overflow-y-auto scroll-overlay">
                  <div
                    className={cn(
                      "px-6 py-6 space-y-6 w-full",
                      contentClassName,
                    )}
                  >
                    {children}
                  </div>
                </div>

                {/* Footer */}
                {renderedFooter && (
                  <div
                    className="shrink-0 py-4 border-t border-border-default"
                    style={{ backgroundColor: "hsl(var(--background))" }}
                  >
                    <div className="px-6 flex items-center justify-end gap-3">
                      {renderedFooter}
                    </div>
                  </div>
                )}

                {confirmDiscard && (
                  <ConfirmDialog
                    isOpen
                    zIndex="top"
                    title={t("common.discardChangesTitle")}
                    message={t("common.discardChangesMessage")}
                    confirmText={t("common.discardChanges")}
                    cancelText={t("common.keepEditing")}
                    onConfirm={() => {
                      setConfirmDiscard(false);
                      onClose();
                    }}
                    onCancel={() => setConfirmDiscard(false)}
                  />
                )}
              </motion.div>
            </DialogPrimitive.Content>
          </DialogPrimitive.Portal>
        )}
      </AnimatePresence>
    </DialogPrimitive.Root>
  );
};
