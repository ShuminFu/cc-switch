import { getHeaderHeight } from "@/components/app/types";
import { useAppearance } from "@/components/theme-provider";
import React from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import { ArrowLeft } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  isWindows,
  isLinux,
  DRAG_REGION_ATTR,
  DRAG_REGION_STYLE,
} from "@/lib/platform";
import { isTextEditableTarget } from "@/utils/domUtils";
import { cn } from "@/lib/utils";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { DirtyGuardContext } from "@/hooks/useDirtyGuard";

interface FullScreenPanelProps {
  isOpen: boolean;
  title: string;
  onClose: () => void;
  children: React.ReactNode;
  footer?: React.ReactNode;
  /**
   * 覆盖内容区滚动容器的内边距/间距类。默认 `px-6 py-6 space-y-6`。
   * 通过 `cn`(twMerge) 合并，传入如 `pt-3` 只覆盖顶部内边距，其余保持默认。
   */
  contentClassName?: string;
}

const DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px - match App.tsx

/**
 * Reusable full-screen panel component
 * Built on Radix Dialog (CCS-123): proper dialog stack (Escape only closes
 * the top-most layer), role="dialog" + aria-modal, focus trap and focus
 * restore. Forms inside can register unsaved changes via `useDirtyGuard`.
 * Uses solid theme colors without transparency
 */
export const FullScreenPanel: React.FC<FullScreenPanelProps> = ({
  isOpen,
  title,
  onClose,
  children,
  footer,
  contentClassName,
}) => {
  const { density } = useAppearance();
  const headerHeight = getHeaderHeight(density);
  const { t } = useTranslation();
  const [confirmDiscardOpen, setConfirmDiscardOpen] = React.useState(false);

  // 未保存修改登记表（CCS-123）：子表单通过 useDirtyGuard 上报
  const dirtySourcesRef = React.useRef(new Set<string>());
  const dirtyRegistry = React.useMemo(
    () => ({
      setDirty: (id: string, dirty: boolean) => {
        if (dirty) {
          dirtySourcesRef.current.add(id);
        } else {
          dirtySourcesRef.current.delete(id);
        }
      },
    }),
    [],
  );

  const onCloseRef = React.useRef(onClose);
  React.useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  React.useEffect(() => {
    if (!isOpen) {
      setConfirmDiscardOpen(false);
    }
  }, [isOpen]);

  const requestClose = React.useCallback(() => {
    if (dirtySourcesRef.current.size > 0) {
      setConfirmDiscardOpen(true);
      return;
    }
    onCloseRef.current();
  }, []);

  return (
    <DirtyGuardContext.Provider value={dirtyRegistry}>
      <DialogPrimitive.Root
        open={isOpen}
        onOpenChange={(open) => {
          if (!open) requestClose();
        }}
      >
        <AnimatePresence>
          {isOpen && (
            <DialogPrimitive.Portal forceMount>
              <DialogPrimitive.Content
                forceMount
                asChild
                aria-describedby={undefined}
                onEscapeKeyDown={(event) => {
                  // 让输入框/编辑器自己处理 ESC（比如清空、失焦等）
                  if (isTextEditableTarget(event.target)) {
                    event.preventDefault();
                  }
                }}
                // 面板铺满全屏，"外部"只可能是 toast 等浮层，不应关闭面板
                onInteractOutside={(event) => event.preventDefault()}
              >
                <motion.div
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.2 }}
                  className="fixed inset-0 z-[60] flex flex-col focus:outline-none"
                  style={{ backgroundColor: "hsl(var(--background))" }}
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
                    className="flex-shrink-0 flex items-center"
                    {...DRAG_REGION_ATTR}
                    style={
                      {
                        ...DRAG_REGION_STYLE,
                        backgroundColor: "hsl(var(--background))",
                        height: headerHeight,
                      } as React.CSSProperties
                    }
                  >
                    <div
                      className="px-6 w-full flex items-center gap-4"
                      {...DRAG_REGION_ATTR}
                      style={{ ...DRAG_REGION_STYLE } as React.CSSProperties}
                    >
                      <Button
                        type="button"
                        variant="outline"
                        size="icon"
                        onClick={requestClose}
                        aria-label={t("common.back")}
                        title={t("common.back")}
                        className="rounded-lg select-none"
                        style={
                          { WebkitAppRegion: "no-drag" } as React.CSSProperties
                        }
                      >
                        <ArrowLeft className="h-4 w-4" aria-hidden="true" />
                      </Button>
                      <DialogPrimitive.Title className="text-lg font-semibold text-foreground select-none">
                        {title}
                      </DialogPrimitive.Title>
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
                  {footer && (
                    <div
                      className="flex-shrink-0 py-4 border-t border-border-default"
                      style={{ backgroundColor: "hsl(var(--background))" }}
                    >
                      <div className="px-6 flex items-center justify-end gap-3">
                        {footer}
                      </div>
                    </div>
                  )}
                </motion.div>
              </DialogPrimitive.Content>
            </DialogPrimitive.Portal>
          )}
        </AnimatePresence>
      </DialogPrimitive.Root>
      {confirmDiscardOpen && (
        <ConfirmDialog
          isOpen
          zIndex="top"
          title={t("common.unsavedChangesTitle")}
          message={t("common.unsavedChangesMessage")}
          confirmText={t("common.discardChanges")}
          onConfirm={() => {
            setConfirmDiscardOpen(false);
            dirtySourcesRef.current.clear();
            onCloseRef.current();
          }}
          onCancel={() => setConfirmDiscardOpen(false)}
        />
      )}
    </DirtyGuardContext.Provider>
  );
};
