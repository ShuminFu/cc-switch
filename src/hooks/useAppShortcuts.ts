import { useEffect, useRef } from "react";
import type { AppId } from "@/lib/api";
import { isMac } from "@/lib/platform";
import { isTextEditableTarget } from "@/utils/domUtils";

/** Cmd/Ctrl+1..N select the Nth visible app; there are at most 8 apps. */
const MAX_APP_SHORTCUTS = 8;

export type AppShortcutAction =
  | { type: "openSettings" }
  | { type: "back" }
  | { type: "switchApp"; app: AppId }
  | { type: "addProvider" };

export type AppShortcutEvent = Pick<
  KeyboardEvent,
  | "key"
  | "metaKey"
  | "ctrlKey"
  | "altKey"
  | "shiftKey"
  | "isComposing"
  | "defaultPrevented"
  | "target"
>;

export interface AppShortcutContext {
  currentView: string;
  /** Visible apps in AppSwitcher order. */
  visibleAppIds: readonly AppId[];
  dialogOpen: boolean;
}

/**
 * A modal layer is open: FullScreenPanel sets `body.style.overflow`, Radix
 * dialogs/menus lock scrolling via the `data-scroll-locked` body attribute.
 */
export const isModalLayerOpen = (): boolean =>
  document.body.style.overflow === "hidden" ||
  document.body.hasAttribute("data-scroll-locked");

export function resolveAppShortcut(
  event: AppShortcutEvent,
  ctx: AppShortcutContext,
): AppShortcutAction | null {
  const mod = event.metaKey || event.ctrlKey;

  if (event.key === "," && mod) {
    return { type: "openSettings" };
  }

  if (event.key === "Escape") {
    if (event.defaultPrevented || ctx.dialogOpen) return null;
    if (ctx.currentView === "providers") return null;
    if (isTextEditableTarget(event.target)) return null;
    return { type: "back" };
  }

  if (
    !mod ||
    event.altKey ||
    event.shiftKey ||
    event.isComposing ||
    event.defaultPrevented ||
    ctx.dialogOpen ||
    ctx.currentView !== "providers" ||
    isTextEditableTarget(event.target)
  ) {
    return null;
  }

  if (/^[1-9]$/.test(event.key)) {
    const position = Number(event.key);
    if (position > MAX_APP_SHORTCUTS) return null;
    const app = ctx.visibleAppIds[position - 1];
    return app ? { type: "switchApp", app } : null;
  }

  if (event.key.toLowerCase() === "n") {
    return { type: "addProvider" };
  }

  return null;
}

/** Human-readable shortcut for the app at 1-based `position`, e.g. "⌘2". */
export const getAppShortcutLabel = (position: number): string | undefined => {
  if (position < 1 || position > MAX_APP_SHORTCUTS) return undefined;
  return isMac() ? `⌘${position}` : `Ctrl+${position}`;
};

interface UseAppShortcutsOptions {
  currentViewRef: { readonly current: string };
  visibleAppIds: readonly AppId[];
  onOpenSettings: () => void;
  onBack: () => void;
  onSwitchApp: (app: AppId) => void;
  onAddProvider: () => void;
  /**
   * A dialog or panel tracked in the caller's state is open. Treated like an
   * open modal layer, without relying on body styles alone.
   */
  isBlocked?: boolean;
}

/** Registers the app-wide keyboard shortcuts on `window`. */
export function useAppShortcuts({
  currentViewRef,
  visibleAppIds,
  onOpenSettings,
  onBack,
  onSwitchApp,
  onAddProvider,
  isBlocked = false,
}: UseAppShortcutsOptions) {
  const latestRef = useRef({
    visibleAppIds,
    onOpenSettings,
    onBack,
    onSwitchApp,
    onAddProvider,
    isBlocked,
  });

  useEffect(() => {
    latestRef.current = {
      visibleAppIds,
      onOpenSettings,
      onBack,
      onSwitchApp,
      onAddProvider,
      isBlocked,
    };
  });

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      const latest = latestRef.current;
      const action = resolveAppShortcut(event, {
        currentView: currentViewRef.current,
        visibleAppIds: latest.visibleAppIds,
        dialogOpen: latest.isBlocked || isModalLayerOpen(),
      });
      if (!action) return;

      event.preventDefault();
      switch (action.type) {
        case "openSettings":
          latest.onOpenSettings();
          break;
        case "back":
          latest.onBack();
          break;
        case "switchApp":
          latest.onSwitchApp(action.app);
          break;
        case "addProvider":
          latest.onAddProvider();
          break;
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [currentViewRef]);
}
