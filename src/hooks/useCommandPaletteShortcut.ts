import { useEffect, useRef } from "react";

/**
 * Global shortcuts for the command palette (Ctrl/Cmd+K, UX-01) and global
 * search (Ctrl/Cmd+Shift+F, UX-06). They work from text fields too, like
 * other app-level shortcuts, because the palette is how users get around.
 */
export function useCommandPaletteShortcut(handlers: {
  onPalette: () => void;
  onSearch: () => void;
}) {
  const ref = useRef(handlers);
  ref.current = handlers;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === "k" && !event.shiftKey) {
        event.preventDefault();
        ref.current.onPalette();
      } else if (key === "f" && event.shiftKey) {
        event.preventDefault();
        ref.current.onSearch();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
