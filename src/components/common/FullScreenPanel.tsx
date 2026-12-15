import React from "react";
import { createPortal } from "react-dom";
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

// 打开中的面板栈（嵌套时只有栈顶面板响应 ESC）以及 body 滚动锁的引用计数。
// 每个面板都在 window 上挂监听器，stopPropagation 拦不住同一目标上的其他监听器，
// 所以必须由栈来决定谁处理 ESC；滚动锁在最后一个面板关闭时才恢复。
const openPanelStack: string[] = [];
let scrollLockCount = 0;
let savedBodyOverflow = "";

function lockBodyScroll() {
  if (scrollLockCount === 0) {
    savedBodyOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
  }
  scrollLockCount += 1;
}

function unlockBodyScroll() {
  scrollLockCount = Math.max(0, scrollLockCount - 1);
  if (scrollLockCount === 0) {
    document.body.style.overflow = savedBodyOverflow;
  }
}
const HEADER_HEIGHT = 64; // px - match App.tsx

function isHidden(element: HTMLElement, container: HTMLElement): boolean {
  if (getComputedStyle(element).visibility === "hidden") return true;
  for (
    let node: HTMLElement | null = element;
    node && node !== container;
    node = node.parentElement
  ) {
    if (getComputedStyle(node).display === "none") return true;
  }
  return false;
}

/** First and last element that Tab can reach inside `container`. */
function getTabbableEdges(
  container: HTMLElement,
): [HTMLElement, HTMLElement] | null {
  const candidates: HTMLElement[] = [];
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_ELEMENT, {
    acceptNode: (node) => {
      const element = node as HTMLElement & { disabled?: boolean };
      const isHiddenInput =
        element.tagName === "INPUT" &&
        (element as HTMLInputElement).type === "hidden";
      if (element.disabled || element.hidden || isHiddenInput) {
        return NodeFilter.FILTER_SKIP;
      }
      return element.tabIndex >= 0
        ? NodeFilter.FILTER_ACCEPT
        : NodeFilter.FILTER_SKIP;
    },
  });
  while (walker.nextNode()) candidates.push(walker.currentNode as HTMLElement);
  const first = candidates.find((element) => !isHidden(element, container));
  const last = candidates
    .reverse()
    .find((element) => !isHidden(element, container));
  return first && last ? [first, last] : null;
}

/**
 * True for an element in a layer opened over the panel, such as a Radix
 * dialog or menu portaled to <body> after it; those keep their own focus.
 */
function isInLayerAbove(element: Element, container: HTMLElement): boolean {
  let layer: Element | null = element;
  while (layer && layer.parentElement !== document.body) {
    layer = layer.parentElement;
  }
  return (
    layer !== null &&
    layer !== container &&
    Boolean(
      container.compareDocumentPosition(layer) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    )
  );
}

/**
 * Keeps Tab and Shift+Tab inside the panel, wrapping at either end, so
 * keyboard users cannot reach the app underneath (CCS-294).
 */
function trapTabKey(event: KeyboardEvent, container: HTMLElement) {
  const active = document.activeElement;
  const inside = active !== null && container.contains(active);
  if (active && !inside && isInLayerAbove(active, container)) return;

  const edges = getTabbableEdges(container);
  if (!edges) {
    event.preventDefault();
    container.focus({ preventScroll: true });
    return;
  }
  const [first, last] = edges;
  if (!inside) {
    event.preventDefault();
    (event.shiftKey ? last : first).focus();
    return;
  }
  if (event.shiftKey) {
    // On the first element, or before it (the panel itself).
    if (
      active === first ||
      first.compareDocumentPosition(active) & Node.DOCUMENT_POSITION_PRECEDING
    ) {
      event.preventDefault();
      last.focus();
    }
  } else if (
    active === last ||
    last.compareDocumentPosition(active) & Node.DOCUMENT_POSITION_FOLLOWING
  ) {
    event.preventDefault();
    first.focus();
  }
}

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
}) => {
  const { t } = useTranslation();
  const panelId = React.useId();
  const titleId = `${panelId}-title`;
  const containerRef = React.useRef<HTMLDivElement>(null);

  // 入栈 + 滚动锁 + 焦点管理：打开时把焦点移入面板，关闭时还给打开者
  React.useEffect(() => {
    if (!isOpen) return;

    openPanelStack.push(panelId);
    lockBodyScroll();

    const opener =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    const container = containerRef.current;
    if (container && !container.contains(document.activeElement)) {
      container.focus({ preventScroll: true });
    }

    return () => {
      const index = openPanelStack.lastIndexOf(panelId);
      if (index !== -1) openPanelStack.splice(index, 1);
      unlockBodyScroll();
      if (opener && opener.isConnected) {
        opener.focus({ preventScroll: true });
      }
    };
  }, [isOpen, panelId]);

  // ESC 键关闭面板；Tab 不离开最上层面板
  const onCloseRef = React.useRef(onClose);

  React.useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  React.useEffect(() => {
    if (!isOpen) return;

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Tab") {
        // A layer inside the panel may already have moved focus.
        if (event.defaultPrevented) return;
        // A Tab during IME composition belongs to the IME (as in isImeEnter).
        if (event.isComposing || event.keyCode === 229) return;
        if (openPanelStack[openPanelStack.length - 1] !== panelId) return;
        if (containerRef.current) trapTabKey(event, containerRef.current);
        return;
      }

      if (event.key === "Escape") {
        // 子组件（例如 Radix 的 Select/Dialog/Dropdown）如果已经消费了 ESC，就不要再关闭整个面板
        if (event.defaultPrevented) {
          return;
        }

        // 嵌套时只让最上层面板处理
        if (openPanelStack[openPanelStack.length - 1] !== panelId) {
          return;
        }

        if (isTextEditableTarget(event.target)) {
          return; // 让输入框自己处理 ESC（比如清空、失焦等）
        }

        // preventDefault 让 App.tsx 的全局监听（检查 defaultPrevented）跳过此事件
        event.preventDefault();
        event.stopPropagation();
        onCloseRef.current();
      }
    };

    // 使用冒泡阶段监听，让子组件（如 Radix UI）优先处理 ESC
    window.addEventListener("keydown", handleKeyDown, false);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, false);
    };
  }, [isOpen, panelId]);

  return createPortal(
    <AnimatePresence>
      {isOpen && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.2 }}
          ref={containerRef}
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
                onClick={onClose}
                aria-label={t("common.back")}
                className="rounded-lg select-none"
                style={{ WebkitAppRegion: "no-drag" } as React.CSSProperties}
              >
                <ArrowLeft className="h-4 w-4" />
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
            <div className={cn("px-6 py-6 space-y-6 w-full", contentClassName)}>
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
    </AnimatePresence>,
    document.body,
  );
};
