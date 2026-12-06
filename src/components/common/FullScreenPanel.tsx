import React from "react";
import { createPortal } from "react-dom";
import { motion, AnimatePresence } from "framer-motion";
import { ArrowLeft } from "lucide-react";
import { useTranslation } from "react-i18next";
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
  /**
   * 存在未保存的修改。为 true 时，返回按钮与 ESC 会先弹出“放弃修改”确认框。
   * 不传则面板不启用未保存守卫。
   */
  isDirty?: boolean;
  /** 提供后启用 Mod+S（Cmd/Ctrl+S）保存快捷键 */
  onSave?: () => void | Promise<unknown>;
  /** 为 true 时 Mod+S 不触发保存（例如正在保存中） */
  saveDisabled?: boolean;
}

const DRAG_BAR_HEIGHT = isWindows() || isLinux() ? 0 : 28; // px - match App.tsx
const HEADER_HEIGHT = 64; // px - match App.tsx

interface PanelEntry {
  id: string;
  /** Ids of the panels this one is rendered inside (outermost first). */
  ancestors: readonly string[];
  element: HTMLElement | null;
}

/**
 * Open panels, bottom to top. Only the last entry (the top-most panel) reacts
 * to keyboard shortcuts, so Escape inside a nested panel never reaches the
 * outer one regardless of listener registration order.
 */
const panelStack: PanelEntry[] = [];
/** Number of open panels holding the body scroll lock. */
let scrollLockCount = 0;

/** Ancestor panel ids for nested panels (portals keep React context). */
const PanelAncestryContext = React.createContext<readonly string[]>([]);

const pushPanel = (entry: PanelEntry) => {
  // Effects run child-first, so a nested panel that opens in the same commit as
  // its parent registers first; keep it above the parent anyway.
  const firstDescendant = panelStack.findIndex((other) =>
    other.ancestors.includes(entry.id),
  );
  if (firstDescendant === -1) {
    panelStack.push(entry);
  } else {
    panelStack.splice(firstDescendant, 0, entry);
  }
};

const removePanel = (panelId: string) => {
  const index = panelStack.findIndex((entry) => entry.id === panelId);
  if (index !== -1) panelStack.splice(index, 1);
};

const getTopPanel = (): PanelEntry | undefined =>
  panelStack[panelStack.length - 1];

const isTopPanel = (panelId: string) => getTopPanel()?.id === panelId;

const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  'input:not([disabled]):not([type="hidden"])',
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
  '[contenteditable="true"]',
].join(",");

/**
 * Tabbable descendants in DOM order. Deliberately does not filter on
 * `offsetParent` (always null in jsdom); hidden/inert subtrees and explicit
 * `tabindex="-1"` elements (e.g. Radix's visually hidden native select) are
 * skipped.
 */
const getFocusableElements = (container: HTMLElement): HTMLElement[] =>
  Array.from(
    container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
  ).filter(
    (el) =>
      el.getAttribute("tabindex") !== "-1" && !el.closest("[hidden],[inert]"),
  );

/**
 * Reusable full-screen panel component
 * Handles portal rendering, header with back button, and footer
 * Uses solid theme colors without transparency
 */
export const FullScreenPanel: React.FC<FullScreenPanelProps> = ({
  isOpen,
  title,
  onClose,
  children,
  footer,
  contentClassName,
  isDirty,
  onSave,
  saveDisabled = false,
}) => {
  const { t } = useTranslation();
  const reactId = React.useId();
  const panelId = `fullscreen-panel-${reactId}`;
  const titleId = `${panelId}-title`;
  const panelRef = React.useRef<HTMLDivElement>(null);
  const restoreFocusRef = React.useRef<HTMLElement | null>(null);
  const ancestors = React.useContext(PanelAncestryContext);
  const childAncestors = React.useMemo(
    () => [...ancestors, panelId],
    [ancestors, panelId],
  );

  // 键盘监听器只注册一次，通过 ref 读取最新的 props
  const latestRef = React.useRef({ onClose, isDirty, onSave, saveDisabled });
  React.useLayoutEffect(() => {
    latestRef.current = { onClose, isDirty, onSave, saveDisabled };
  });

  // “放弃修改”确认框；打开期间面板自身的键盘处理全部跳过
  const [discardConfirmOpen, setDiscardConfirmOpenState] =
    React.useState(false);
  const discardConfirmOpenRef = React.useRef(false);
  const setDiscardConfirmOpen = React.useCallback((open: boolean) => {
    discardConfirmOpenRef.current = open;
    setDiscardConfirmOpenState(open);
  }, []);

  // 确认框没有 Radix Trigger，关闭时 Radix 不会归还焦点：自行记录并恢复
  const focusBeforeConfirmRef = React.useRef<HTMLElement | null>(null);
  // 用户选择“放弃修改”时焦点所在的确认框：面板关闭时它仍在退出动画中，
  // 焦点停在其中也视为丢失，需要恢复到打开面板前的元素
  const discardDialogRef = React.useRef<HTMLElement | null>(null);

  React.useEffect(() => {
    if (!isOpen) setDiscardConfirmOpen(false);
  }, [isOpen, setDiscardConfirmOpen]);

  // 返回按钮与 ESC 的统一出口：有未保存修改时先确认
  const requestClose = React.useCallback(() => {
    if (discardConfirmOpenRef.current) return;
    if (latestRef.current.isDirty === true) {
      const active = document.activeElement;
      focusBeforeConfirmRef.current =
        active instanceof HTMLElement ? active : null;
      setDiscardConfirmOpen(true);
      return;
    }
    latestRef.current.onClose();
  }, [setDiscardConfirmOpen]);

  const handleDiscardConfirm = React.useCallback(() => {
    const active = document.activeElement;
    discardDialogRef.current =
      active instanceof HTMLElement
        ? active.closest<HTMLElement>('[role="dialog"]')
        : null;
    setDiscardConfirmOpen(false);
    latestRef.current.onClose();
  }, [setDiscardConfirmOpen]);

  const handleDiscardCancel = React.useCallback(() => {
    setDiscardConfirmOpen(false);
  }, [setDiscardConfirmOpen]);

  // 记录打开面板前的焦点元素。insertion effect 在子元素 autoFocus（layout 阶段）之前执行，
  // 普通 effect 中读取 document.activeElement 会拿到已获得焦点的子元素。
  React.useInsertionEffect(() => {
    if (isOpen) {
      const active = document.activeElement;
      restoreFocusRef.current = active instanceof HTMLElement ? active : null;
    }
  }, [isOpen]);

  // 面板栈 + 引用计数的滚动锁 + 关闭时恢复焦点。
  // 在 isOpen=false 或卸载时清理（不等待退出动画），增减严格对称以兼容 StrictMode。
  React.useEffect(() => {
    if (!isOpen) return;

    const panelElement = panelRef.current;
    discardDialogRef.current = null;
    focusBeforeConfirmRef.current = null;
    pushPanel({ id: panelId, ancestors, element: panelElement });
    if (scrollLockCount++ === 0) {
      document.body.style.overflow = "hidden";
    }
    const restoreTarget = restoreFocusRef.current;

    return () => {
      removePanel(panelId);
      if (--scrollLockCount === 0) {
        document.body.style.overflow = "";
      }

      // 延迟到微任务：StrictMode 的模拟卸载会立即重新打开面板，此时不应恢复焦点。
      queueMicrotask(() => {
        if (panelStack.some((entry) => entry.id === panelId)) return;
        const active = document.activeElement;
        const discardDialog = discardDialogRef.current;
        const focusIsLost =
          !active ||
          active === document.body ||
          (panelElement !== null && panelElement.contains(active)) ||
          (discardDialog !== null && discardDialog.contains(active));
        // 只有焦点仍停留在正在关闭的面板中（或已丢失）时才恢复，避免抢走其它弹窗的焦点
        if (!focusIsLost) return;

        const canRestore =
          restoreTarget !== null &&
          restoreTarget !== document.body &&
          restoreTarget.isConnected;
        // 仍有面板打开时，焦点必须回到其中（恢复目标不在其内则聚焦面板本身）
        const topElement = getTopPanel()?.element ?? null;
        if (
          topElement &&
          topElement.isConnected &&
          !(canRestore && topElement.contains(restoreTarget))
        ) {
          topElement.focus({ preventScroll: true });
        } else if (canRestore) {
          restoreTarget.focus({ preventScroll: true });
        }
      });
    };
  }, [isOpen, panelId, ancestors]);

  // 确认框关闭而面板仍打开（“继续编辑”）时，把焦点还给打开确认框前的元素
  React.useEffect(() => {
    if (!isOpen || discardConfirmOpen) return;
    const target = focusBeforeConfirmRef.current;
    if (target === null) return;
    focusBeforeConfirmRef.current = null;
    discardDialogRef.current = null;
    const panel = panelRef.current;
    if (!panel) return;
    const focusTarget =
      target.isConnected && panel.contains(target) ? target : panel;
    focusTarget.focus({ preventScroll: true });
  }, [isOpen, discardConfirmOpen]);

  // 打开时将焦点移入面板（若子元素已通过 autoFocus 获得焦点则不抢占）
  React.useEffect(() => {
    if (!isOpen || !isTopPanel(panelId)) return;
    const panel = panelRef.current;
    if (panel && !panel.contains(document.activeElement)) {
      panel.focus({ preventScroll: true });
    }
  }, [isOpen, panelId]);

  React.useEffect(() => {
    if (!isOpen) return;

    const handleTab = (event: KeyboardEvent) => {
      const panel = panelRef.current;
      if (!panel || event.defaultPrevented) return;

      // 面板外的目标（如 Radix Select/Popover/Dialog 的 portal）交给它们自己处理
      const target = event.target;
      const targetInPanel = target instanceof Node && panel.contains(target);
      if (!targetInPanel && target !== document.body) return;

      const focusables = getFocusableElements(panel);
      if (focusables.length === 0) {
        event.preventDefault();
        panel.focus({ preventScroll: true });
        return;
      }

      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      const active = document.activeElement;
      const activeInPanel = active !== null && panel.contains(active);

      if (event.shiftKey) {
        if (!activeInPanel || active === panel || active === first) {
          event.preventDefault();
          last.focus();
        }
      } else if (!activeInPanel || active === last) {
        event.preventDefault();
        first.focus();
      }
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      // 只有最上层的面板响应键盘事件，嵌套面板中按 ESC 不会关闭外层面板
      if (!isTopPanel(panelId)) return;
      // 放弃修改确认框打开时交给确认框自己处理（Radix 会消费关闭它的 ESC）
      if (discardConfirmOpenRef.current) return;

      // Mod+S 保存（CodeMirror 未绑定 Mod-s，在编辑器内同样有效）
      if (
        (event.metaKey || event.ctrlKey) &&
        typeof event.key === "string" &&
        event.key.toLowerCase() === "s"
      ) {
        const { onSave: save, saveDisabled: disabled } = latestRef.current;
        if (!save) return;
        // 始终阻止默认行为，避免 webview 自身的“保存页面”
        event.preventDefault();
        if (event.repeat || disabled) return;
        void save();
        return;
      }

      if (event.key === "Tab") {
        handleTab(event);
        return;
      }

      if (event.key === "Escape") {
        // 子组件（例如 Radix 的 Select/Dialog/Dropdown）如果已经消费了 ESC，就不要再关闭整个面板
        if (event.defaultPrevented) {
          return;
        }

        if (isTextEditableTarget(event.target)) {
          return; // 让输入框自己处理 ESC（比如清空、失焦等）
        }

        // 标记为已处理：同一事件上的其它监听器（外层面板、App.tsx 全局监听）会跳过
        event.preventDefault();
        event.stopPropagation();
        requestClose();
      }
    };

    // 使用冒泡阶段监听，让子组件（如 Radix UI）优先处理 ESC
    window.addEventListener("keydown", handleKeyDown, false);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, false);
    };
  }, [isOpen, panelId, requestClose]);

  return createPortal(
    <PanelAncestryContext.Provider value={childAncestors}>
      <AnimatePresence>
        {isOpen && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.2 }}
            ref={panelRef}
            role="dialog"
            aria-modal="true"
            aria-labelledby={titleId}
            tabIndex={-1}
            className="fixed inset-0 z-[60] flex flex-col outline-none"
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
                  height: HEADER_HEIGHT,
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
                  className="rounded-lg select-none"
                  style={{ WebkitAppRegion: "no-drag" } as React.CSSProperties}
                >
                  <ArrowLeft className="h-4 w-4" aria-hidden="true" />
                </Button>
                <h2
                  id={titleId}
                  className="text-lg font-semibold text-foreground select-none"
                >
                  {title}
                </h2>
              </div>
            </div>

            {/* Content */}
            <div className="flex-1 overflow-y-auto scroll-overlay">
              <div
                className={cn("px-6 py-6 space-y-6 w-full", contentClassName)}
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
        )}
      </AnimatePresence>
      {/* 只有接入未保存守卫（传入 isDirty）的面板才渲染确认框 */}
      {(isDirty !== undefined || discardConfirmOpen) && (
        <ConfirmDialog
          isOpen={isOpen && discardConfirmOpen}
          variant="destructive"
          zIndex="top"
          title={t("common.unsavedChangesTitle")}
          message={t("common.unsavedChangesMessage")}
          confirmText={t("common.discardChanges")}
          cancelText={t("common.keepEditing")}
          onConfirm={handleDiscardConfirm}
          onCancel={handleDiscardCancel}
        />
      )}
    </PanelAncestryContext.Provider>,
    document.body,
  );
};
