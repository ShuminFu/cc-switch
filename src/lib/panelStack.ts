/**
 * Stack of open full-screen panels (FullScreenPanel). Only the top-most panel
 * reacts to Escape, so a nested panel (speed test, common config, ...) does
 * not also close its parent and discard the parent's unsaved edits
 * (FE-PROV-41). While any panel is open the content behind it is inert and
 * page shortcuts are suspended (CCS-091).
 */

interface OpenPanel {
  token: symbol;
  element: () => HTMLElement | null;
}

const openPanelStack: OpenPanel[] = [];

/**
 * Whether any full-screen panel is open. Global shortcuts that act on the
 * page behind the panels check this, so they do not change UI the user
 * cannot see (CCS-091).
 */
export const isAnyPanelOpen = (): boolean => openPanelStack.length > 0;

export const isTopPanel = (token: symbol): boolean =>
  openPanelStack[openPanelStack.length - 1]?.token === token;

/** Register an open panel; `element` returns its dialog element. */
export function pushPanel(
  token: symbol,
  element: () => HTMLElement | null,
): void {
  openPanelStack.push({ token, element });
  syncBackgroundInert();
}

export function removePanel(token: symbol): void {
  const index = openPanelStack.findIndex((panel) => panel.token === token);
  if (index >= 0) openPanelStack.splice(index, 1);
  syncBackgroundInert();
}

// Elements this module made inert, so closing the last panel restores
// exactly those and leaves attributes set by others alone.
const inertedByPanels = new Set<HTMLElement>();

// Live regions (the toast list) stay reachable so announcements and toast
// actions keep working while a panel is open.
const LIVE_REGION = "[data-sonner-toaster], [aria-live]";

/** Collect every child of `container` except live regions (and their path). */
const collectBackground = (container: Element, into: Set<HTMLElement>) => {
  for (const child of Array.from(container.children)) {
    if (!(child instanceof HTMLElement) || child.matches(LIVE_REGION)) {
      continue;
    }
    if (child.querySelector(LIVE_REGION)) collectBackground(child, into);
    else into.add(child);
  }
};

/**
 * Keep the app root and every panel below the top-most one inert (with
 * aria-hidden as a fallback), so Tab and screen-reader navigation cannot
 * leave the open panel for content hidden behind it (CCS-091).
 */
function syncBackgroundInert(): void {
  const wanted = new Set<HTMLElement>();
  if (openPanelStack.length > 0) {
    const top = openPanelStack[openPanelStack.length - 1].element();
    const root = document.getElementById("root");
    if (root && !(top && root.contains(top))) collectBackground(root, wanted);
    for (const panel of openPanelStack.slice(0, -1)) {
      const element = panel.element();
      if (element && element !== top) wanted.add(element);
    }
  }
  for (const element of Array.from(inertedByPanels)) {
    if (wanted.has(element)) continue;
    element.removeAttribute("inert");
    element.removeAttribute("aria-hidden");
    inertedByPanels.delete(element);
  }
  for (const element of wanted) {
    if (inertedByPanels.has(element) || element.hasAttribute("inert")) {
      continue;
    }
    element.setAttribute("inert", "");
    element.setAttribute("aria-hidden", "true");
    inertedByPanels.add(element);
  }
}
