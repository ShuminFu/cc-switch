import { useLayoutEffect, useState, type RefObject } from "react";

/** Nearest ancestor that scrolls vertically (the app's `<main>` usually). */
export function findScrollParent(el: HTMLElement | null): HTMLElement | null {
  let node = el?.parentElement ?? null;
  while (node) {
    const overflowY = window.getComputedStyle(node).overflowY;
    if (overflowY === "auto" || overflowY === "scroll") return node;
    node = node.parentElement;
  }
  return null;
}

/**
 * AX-04: the scroll container of a list that does not scroll by itself,
 * and the list's offset inside it (`scrollMargin` for the virtualizer).
 * Re-measured after every render, so banners above the list are followed.
 */
export function useScrollParent(
  ref: RefObject<HTMLElement>,
  enabled: boolean,
): { scrollElement: HTMLElement | null; scrollMargin: number } {
  const [scrollElement, setScrollElement] = useState<HTMLElement | null>(null);
  const [scrollMargin, setScrollMargin] = useState(0);

  // Runs after every render on purpose (cheap, and guarded by the
  // equality checks below), so content shifting above the list is seen.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    if (!enabled) return;
    const el = ref.current;
    const parent = findScrollParent(el);
    if (parent !== scrollElement) setScrollElement(parent);
    if (!el || !parent) return;
    const margin = Math.round(
      el.getBoundingClientRect().top -
        parent.getBoundingClientRect().top +
        parent.scrollTop,
    );
    if (margin !== scrollMargin) setScrollMargin(margin);
  });

  return { scrollElement, scrollMargin };
}
