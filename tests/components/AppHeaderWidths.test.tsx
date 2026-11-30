/**
 * CCS-809 / CCS-731: at the supported window widths (900 px is the minimum)
 * every header action stays reachable by keyboard. Guards the 900 px
 * regression where the toolbar overflowed and actions could not be reached.
 *
 * jsdom does no layout, so the toolbar width is simulated from
 * `window.innerWidth`: narrower than its content below ~1100 px, which puts
 * the app switcher into compact mode like in the real window.
 */
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppPanelRefs } from "@/components/app/types";

// Children with their own data needs are replaced by a focusable stand-in.
vi.mock("@/components/AppSwitcher", () => ({
  AppSwitcher: ({ compact }: { compact?: boolean }) => (
    <button type="button" data-compact={String(!!compact)}>
      app-switcher
    </button>
  ),
}));
vi.mock("@/components/profiles/ProfileSwitcher", () => ({
  ProfileSwitcher: () => <button type="button">profile-switcher</button>,
}));
vi.mock("@/components/proxy/ProxyToggle", () => ({
  ProxyToggle: () => <button type="button">proxy-toggle</button>,
}));
vi.mock("@/components/proxy/FailoverToggle", () => ({
  FailoverToggle: () => <button type="button">failover-toggle</button>,
}));
vi.mock("@/components/proxy/ClaudeDesktopRouteToggle", () => ({
  ClaudeDesktopRouteToggle: () => <button type="button">route-toggle</button>,
}));
vi.mock("@/components/UpdateBadge", () => ({ UpdateBadge: () => null }));
vi.mock("@/hooks/useSkills", () => ({
  useScanUnmanagedSkills: () => ({ data: [] }),
}));

import { AppHeader } from "@/components/app/AppHeader";

// Width the toolbar content needs; the toolbar gets the window width minus
// the title block and the fixed-size groups around it.
const TOOLBAR_CONTENT_PX = 500;
const toolbarWidth = () => Math.max(0, window.innerWidth - 600);

const observers = new Set<() => void>();
class LayoutResizeObserver {
  private readonly cb: () => void;
  constructor(cb: () => void) {
    this.cb = () => (cb as (entries: unknown[], o: unknown) => void)([], this);
  }
  observe() {
    observers.add(this.cb);
    this.cb();
  }
  unobserve() {}
  disconnect() {
    observers.delete(this.cb);
  }
}

const realResizeObserver = globalThis.ResizeObserver;

beforeEach(() => {
  globalThis.ResizeObserver =
    LayoutResizeObserver as unknown as typeof ResizeObserver;
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(
    toolbarWidth,
  );
  vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockImplementation(
    () => TOOLBAR_CONTENT_PX,
  );
  // The priority+ toolbar (CCS-731) measures each action and the app
  // switcher with getBoundingClientRect: give them widths that add up to
  // TOOLBAR_CONTENT_PX so the same layout model applies.
  const realRect = Element.prototype.getBoundingClientRect;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
    function (this: Element) {
      const rect = realRect.call(this);
      if (this.hasAttribute("data-priority-lead")) {
        const compact = this.querySelector('[data-compact="true"]') !== null;
        return { ...rect, width: compact ? 120 : 300 } as DOMRect;
      }
      if (this.hasAttribute("data-priority-id")) {
        return { ...rect, width: 40 } as DOMRect;
      }
      return rect;
    },
  );
});

afterEach(() => {
  globalThis.ResizeObserver = realResizeObserver;
  observers.clear();
  vi.restoreAllMocks();
});

function setWidth(px: number) {
  Object.defineProperty(window, "innerWidth", {
    configurable: true,
    value: px,
  });
  act(() => {
    window.dispatchEvent(new Event("resize"));
    observers.forEach((cb) => cb());
  });
}

function renderHeader() {
  const panelRefs: AppPanelRefs = {
    promptPanelRef: createRef(),
    mcpPanelRef: createRef(),
    skillsPageRef: createRef(),
    unifiedSkillsPanelRef: createRef(),
  };
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <AppHeader
        dragBarHeight={0}
        currentView="providers"
        setCurrentView={vi.fn()}
        activeApp="claude"
        setActiveApp={vi.fn()}
        sharedFeatureApp="claude"
        visibleApps={{} as never}
        settingsData={
          {
            enableLocalProxy: true,
            enableFailoverToggle: true,
            showProfileSwitcher: true,
          } as never
        }
        isProxyRunning={true}
        isCurrentAppTakeoverActive={true}
        hasSkillsSupport={true}
        hasSessionSupport={true}
        skillsDiscoverySource={"repos" as never}
        panelRefs={panelRefs}
        setSettingsDefaultTab={vi.fn()}
        handleOpenSkillsDiscovery={vi.fn()}
        openHermesWebUI={vi.fn()}
        setIsAddOpen={vi.fn()}
      />
    </QueryClientProvider>,
  );
}

/** Every action of the providers header, by accessible name. */
const ACTIONS = [
  "common.settings",
  "usage.title",
  "proxy-toggle",
  "failover-toggle",
  "profile-switcher",
  "app-switcher",
  "skills.manage",
  "prompts.manage",
  "sessionManager.title",
  "mcp.title",
  "common.add",
];

/** Elements that receive focus when tabbing once through the page. */
async function tabOrder() {
  const user = userEvent.setup();
  (document.activeElement as HTMLElement | null)?.blur();
  const seen: Element[] = [];
  for (let i = 0; i < 60; i++) {
    await user.tab();
    const el = document.activeElement;
    if (!el || el === document.body || seen.includes(el)) break;
    seen.push(el);
  }
  return seen;
}

function isInert(el: Element) {
  for (let node: Element | null = el; node; node = node.parentElement) {
    if (
      node.getAttribute("aria-hidden") === "true" ||
      node.hasAttribute("inert") ||
      /(^|\s)(hidden|invisible|pointer-events-none|opacity-0|w-0)(\s|$)/.test(
        node.getAttribute("class") ?? "",
      )
    ) {
      return true;
    }
  }
  return false;
}

describe.each([900, 1000, 1280])("AppHeader at %i px (CCS-809)", (width) => {
  it("keeps every action reachable by keyboard", async () => {
    setWidth(width);
    renderHeader();
    setWidth(width);

    const order = await tabOrder();
    // Actions that don't fit are moved into the "…" overflow menu (CCS-731);
    // they count as reachable when the menu, opened with the keyboard, lists
    // them.
    const overflowButton = screen.queryByTestId("header-overflow");
    const overflowed = new Set<string>();
    if (overflowButton) {
      expect(order, "overflow menu is not in the tab order").toContain(
        overflowButton,
      );
      const user = userEvent.setup();
      overflowButton.focus();
      await user.keyboard("{Enter}");
      for (const item of await screen.findAllByRole("menuitem")) {
        overflowed.add(
          (item.getAttribute("aria-label") || item.textContent || "").trim(),
        );
      }
      await user.keyboard("{Escape}");
    }
    for (const name of ACTIONS) {
      const action = screen.queryByRole("button", { name });
      if (!action) {
        expect(
          overflowed.has(name),
          `${name} is neither a button nor in the overflow menu`,
        ).toBe(true);
        continue;
      }
      expect(action, name).not.toBeDisabled();
      expect(isInert(action), `${name} is hidden`).toBe(false);
      expect(order, `${name} is not in the tab order`).toContain(action);
    }
  });

  it("keeps Add outside the horizontally scrolling toolbar", () => {
    setWidth(width);
    renderHeader();
    const add = screen.getByRole("button", { name: "common.add" });
    for (let node = add.parentElement; node; node = node.parentElement) {
      expect(node.className).not.toMatch(/overflow-(x-)?(auto|scroll|hidden)/);
    }
  });
});

describe("AppHeader compact switcher (CCS-809)", () => {
  it("compacts the app switcher only when the toolbar overflows", () => {
    setWidth(900);
    renderHeader();
    setWidth(900);
    expect(
      screen.getByRole("button", { name: "app-switcher" }),
    ).toHaveAttribute("data-compact", "true");
  });
});
