import { useCallback, useLayoutEffect, useRef, useState } from "react";

/**
 * Priority+ layout (CCS-731): actions that do not fit in the toolbar move
 * into a "…" overflow menu, lowest priority first, instead of scrolling out
 * of view.
 */
export interface PriorityItem {
  id: string;
  /** Lower numbers stay visible longer. */
  priority: number;
}

export interface PriorityLayoutInput {
  /** Width available to the lead element, the items and the more button. */
  available: number;
  items: readonly PriorityItem[];
  widths: Readonly<Record<string, number>>;
  /** Width of the overflow ("…") button. */
  moreWidth: number;
  gap?: number;
  /**
   * Optional element in front of the items (the app switcher) with a
   * normal and a compact width; it compacts before any item is hidden.
   */
  lead?: { full: number; compact: number };
}

export interface PriorityLayout {
  hidden: ReadonlySet<string>;
  leadCompact: boolean;
}

/** Pure layout decision so it can be tested without a DOM. */
export function computePriorityLayout({
  available,
  items,
  widths,
  moreWidth,
  gap = 6,
  lead,
}: PriorityLayoutInput): PriorityLayout {
  const itemWidth = (id: string) => (widths[id] ?? 32) + gap;
  const total = items.reduce((sum, item) => sum + itemWidth(item.id), 0);
  const leadFull = lead ? lead.full + gap : 0;
  if (leadFull + total <= available) {
    return { hidden: new Set(), leadCompact: false };
  }
  const leadCompact = Boolean(lead);
  const leadWidth = lead ? lead.compact + gap : 0;
  if (leadWidth + total <= available) {
    return { hidden: new Set(), leadCompact };
  }
  // Hide lowest priority first (later items first among equal priority)
  // until the rest plus the more button fit.
  const order = items
    .map((item, index) => ({ item, index }))
    .sort((a, b) => b.item.priority - a.item.priority || b.index - a.index);
  const hidden = new Set<string>();
  let used = leadWidth + total + moreWidth + gap;
  for (const { item } of order) {
    if (used <= available) break;
    hidden.add(item.id);
    used -= itemWidth(item.id);
  }
  return { hidden, leadCompact };
}

const sameSet = (a: ReadonlySet<string>, b: ReadonlySet<string>) =>
  a.size === b.size && [...a].every((x) => b.has(x));

/**
 * Measures the container and the rendered items (widths are cached, so a
 * hidden item keeps its last width) and returns which items overflow.
 * Items must carry `data-priority-id`; the lead element `data-priority-lead`.
 */
export function usePriorityOverflow(
  containerRef: React.RefObject<HTMLElement | null>,
  items: readonly PriorityItem[],
  options: { moreWidth?: number; gap?: number; hasLead?: boolean } = {},
): PriorityLayout {
  const { moreWidth = 32, gap = 6, hasLead = false } = options;
  const widthsRef = useRef<Record<string, number>>({});
  const leadRef = useRef<{ full?: number; compact?: number }>({});
  const [layout, setLayout] = useState<PriorityLayout>({
    hidden: new Set(),
    leadCompact: false,
  });
  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  const itemsKey = items.map((i) => `${i.id}:${i.priority}`).join("|");
  const itemsRef = useRef(items);
  itemsRef.current = items;

  const recompute = useCallback(() => {
    const container = containerRef.current;
    if (!container) return;
    for (const el of container.querySelectorAll<HTMLElement>(
      "[data-priority-id]",
    )) {
      const width = el.getBoundingClientRect().width;
      if (width > 0) widthsRef.current[el.dataset.priorityId!] = width;
    }
    let lead: PriorityLayoutInput["lead"];
    if (hasLead) {
      const leadEl = container.querySelector<HTMLElement>(
        "[data-priority-lead]",
      );
      const width = leadEl?.getBoundingClientRect().width ?? 0;
      if (width > 0) {
        if (layoutRef.current.leadCompact) leadRef.current.compact = width;
        else leadRef.current.full = width;
      }
      const { full, compact } = leadRef.current;
      lead = {
        full: full ?? (compact ? compact * 2.5 : 0),
        compact: compact ?? (full ? full * 0.4 : 0),
      };
    }
    const next = computePriorityLayout({
      available: container.clientWidth,
      items: itemsRef.current,
      widths: widthsRef.current,
      moreWidth,
      gap,
      lead,
    });
    const prev = layoutRef.current;
    if (
      next.leadCompact !== prev.leadCompact ||
      !sameSet(next.hidden, prev.hidden)
    ) {
      setLayout(next);
    }
  }, [containerRef, gap, hasLead, moreWidth]);

  useLayoutEffect(() => {
    recompute();
  }, [recompute, itemsKey]);

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => recompute());
    observer.observe(container);
    const leadEl = container.querySelector("[data-priority-lead]");
    if (leadEl) observer.observe(leadEl);
    return () => observer.disconnect();
  }, [containerRef, recompute, itemsKey]);

  return layout;
}
