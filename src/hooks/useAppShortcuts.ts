import { useEffect, useRef } from "react";
import { isModKey } from "@/lib/platform";
import { isTextEditableTarget } from "@/utils/domUtils";

interface AppShortcutHandlers<V extends string> {
  currentView: V;
  openSettings: () => void;
  openShortcutsHelp: () => void;
  /** Esc：从非首页视图返回（参数为当前视图） */
  goBack: (view: V) => void;
}

/**
 * 应用级快捷键（UX-22）。自 App.tsx 拆出（REF-20）。
 *
 * - ⌘ / Ctrl + `,`：打开设置
 * - `?`：快捷键速查表（输入框内不拦截）
 * - Esc：返回首页（对话框打开、输入框聚焦或已在首页时不处理）
 */
export function useAppShortcuts<V extends string>({
  currentView,
  openSettings,
  openShortcutsHelp,
  goBack,
}: AppShortcutHandlers<V>) {
  const viewRef = useRef(currentView);
  viewRef.current = currentView;
  const handlersRef = useRef({ openSettings, openShortcutsHelp, goBack });
  handlersRef.current = { openSettings, openShortcutsHelp, goBack };

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      const handlers = handlersRef.current;
      if (event.key === "," && isModKey(event)) {
        event.preventDefault();
        handlers.openSettings();
        return;
      }

      if (
        event.key === "?" &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.altKey &&
        !isTextEditableTarget(event.target)
      ) {
        event.preventDefault();
        handlers.openShortcutsHelp();
        return;
      }

      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (document.body.style.overflow === "hidden") return;
      const view = viewRef.current;
      if (view === "providers") return;
      if (isTextEditableTarget(event.target)) return;

      event.preventDefault();
      handlers.goBack(view);
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);
}
