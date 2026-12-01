import {
  useCallback,
  useEffect,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import { getSettingsEntry } from "./settingsIndex";

/**
 * Reveals a setting (CCS-736): switches to its tab, opens its accordion
 * item, waits for the (lazily loaded) content to mount, scrolls to it,
 * focuses it and highlights it briefly.
 */
export function useSettingsReveal({
  containerRef,
  activeTab,
  setActiveTab,
  openSections,
  setOpenSections,
}: {
  containerRef: RefObject<HTMLDivElement>;
  activeTab: string;
  setActiveTab: (tab: string) => void;
  openSections: string[];
  setOpenSections: Dispatch<SetStateAction<string[]>>;
}) {
  const [pendingAnchor, setPendingAnchor] = useState<string | null>(null);
  const [highlighted, setHighlighted] = useState<string | null>(null);

  const revealSetting = useCallback(
    (id: string) => {
      const entry = getSettingsEntry(id);
      if (!entry) return;
      setActiveTab(entry.tab);
      if (entry.section) {
        const section = entry.section;
        setOpenSections((prev) =>
          prev.includes(section) ? prev : [...prev, section],
        );
      }
      setPendingAnchor(id);
    },
    [setActiveTab, setOpenSections],
  );

  useEffect(() => {
    if (!pendingAnchor) return;
    let frame = 0;
    let attempts = 0;
    const tryReveal = () => {
      const el = containerRef.current?.querySelector<HTMLElement>(
        `[data-settings-anchor="${pendingAnchor}"]`,
      );
      if (!el) {
        // The tab chunk / accordion may still be mounting.
        if (++attempts < 120) frame = requestAnimationFrame(tryReveal);
        else setPendingAnchor(null);
        return;
      }
      el.scrollIntoView?.({ block: "center" });
      const focusTarget =
        el.querySelector<HTMLElement>(
          'button, [role="switch"], input, select, textarea, [tabindex]:not([tabindex="-1"])',
        ) ?? el;
      if (focusTarget === el) el.tabIndex = -1;
      focusTarget.focus({ preventScroll: true });
      setHighlighted(pendingAnchor);
      setPendingAnchor(null);
    };
    frame = requestAnimationFrame(tryReveal);
    return () => cancelAnimationFrame(frame);
  }, [containerRef, pendingAnchor, activeTab, openSections]);

  useEffect(() => {
    if (!highlighted) return;
    const el = containerRef.current?.querySelector<HTMLElement>(
      `[data-settings-anchor="${highlighted}"]`,
    );
    el?.setAttribute("data-settings-highlight", "");
    const timer = setTimeout(() => {
      el?.removeAttribute("data-settings-highlight");
      setHighlighted(null);
    }, 2000);
    return () => {
      clearTimeout(timer);
      el?.removeAttribute("data-settings-highlight");
    };
  }, [containerRef, highlighted]);

  return { revealSetting, pendingAnchor };
}
