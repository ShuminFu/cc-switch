import { createRef } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { AppHeader, type AppHeaderProps } from "@/components/app/AppHeader";
import type { View } from "@/components/app/types";
import { computePriorityLayout } from "@/hooks/usePriorityOverflow";
import type { Settings, VisibleApps } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/components/UpdateBadge", () => ({
  UpdateBadge: () => null,
}));

/*
 * jsdom has no layout, so widths are modelled: the header has fixed parts
 * (title, settings, toggles, add button) and the priority container gets
 * the rest of the window width. Icon buttons are 32 px, labelled buttons
 * 140 px; an app tab is 100 px wide (40 px compact).
 */
const FIXED_HEADER_PARTS = 700;
let windowWidth = 1280;

const widthOf = (el: Element): number => {
  if (el.hasAttribute("data-priority-lead")) {
    const tabs = el.querySelectorAll("button");
    const compact = el.querySelector(".max-w-0") !== null;
    return tabs.length * (compact ? 40 : 100) + 8;
  }
  if (el.hasAttribute("data-priority-id")) {
    return el.querySelector("button")?.textContent?.trim() ? 140 : 32;
  }
  return 0;
};

const originalRect = Element.prototype.getBoundingClientRect;
const originalClientWidth = Object.getOwnPropertyDescriptor(
  Element.prototype,
  "clientWidth",
);

beforeAll(() => {
  Element.prototype.getBoundingClientRect = function () {
    const width = widthOf(this);
    return {
      width,
      height: 32,
      top: 0,
      left: 0,
      right: width,
      bottom: 32,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    } as DOMRect;
  };
  Object.defineProperty(Element.prototype, "clientWidth", {
    configurable: true,
    get() {
      return (this as Element).hasAttribute("data-priority-container")
        ? windowWidth - FIXED_HEADER_PARTS
        : 0;
    },
  });
});

afterAll(() => {
  Element.prototype.getBoundingClientRect = originalRect;
  if (originalClientWidth) {
    Object.defineProperty(
      Element.prototype,
      "clientWidth",
      originalClientWidth,
    );
  }
});

const visibleApps: VisibleApps = {
  claude: true,
  "claude-desktop": false,
  codex: true,
  gemini: true,
  grokbuild: false,
  opencode: true,
  openclaw: false,
  hermes: false,
};

const makeProps = (currentView: View): AppHeaderProps => ({
  dragBarHeight: 0,
  currentView,
  setCurrentView: vi.fn(),
  activeApp: "claude",
  setActiveApp: vi.fn(),
  sharedFeatureApp: "claude",
  visibleApps,
  settingsData: { showProfileSwitcher: false } as Settings,
  isProxyRunning: false,
  isCurrentAppTakeoverActive: false,
  hasSkillsSupport: true,
  hasSessionSupport: true,
  skillsDiscoverySource: "repos",
  panelRefs: {
    promptPanelRef: createRef(),
    mcpPanelRef: createRef(),
    skillsPageRef: createRef(),
    unifiedSkillsPanelRef: createRef(),
  },
  setSettingsDefaultTab: vi.fn(),
  handleOpenSkillsDiscovery: vi.fn(),
  openHermesWebUI: vi.fn(),
  setIsAddOpen: vi.fn(),
});

const nameOf = (el: Element) =>
  (
    el.getAttribute("aria-label") ||
    el.getAttribute("title") ||
    el.textContent ||
    ""
  ).trim();

/** Every action reachable with Tab, plus the items of the overflow menu. */
async function keyboardReachableActions(): Promise<{
  names: Set<string>;
  overflowed: string[];
}> {
  const user = userEvent.setup();
  const names = new Set<string>();
  document.body.focus();
  let overflowButton: HTMLElement | null = null;
  for (let i = 0; i < 60; i++) {
    await user.tab();
    const el = document.activeElement as HTMLElement | null;
    if (!el || el === document.body) break;
    if (names.has(nameOf(el)) && el.dataset.seen) break;
    el.dataset.seen = "1";
    names.add(nameOf(el));
    if (el.dataset.testid === "header-overflow") overflowButton = el;
  }
  const overflowed: string[] = [];
  if (overflowButton) {
    overflowButton.focus();
    await user.keyboard("{Enter}");
    const items = await screen.findAllByRole("menuitem");
    for (const item of items) {
      overflowed.push(nameOf(item));
      names.add(nameOf(item));
    }
    await user.keyboard("{Escape}");
  }
  return { names, overflowed };
}

const renderHeader = (view: View) =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <AppHeader {...makeProps(view)} />
    </QueryClientProvider>,
  );

describe("responsive header (CCS-731)", () => {
  const providerActions = [
    "skills.manage",
    "prompts.manage",
    "sessionManager.title",
    "mcp.title",
    "common.add",
    "common.settings",
  ];

  it.each([1280, 1000, 900])(
    "keeps every provider-view action reachable by keyboard at %ipx",
    async (width) => {
      windowWidth = width;
      renderHeader("providers");
      const { names, overflowed } = await keyboardReachableActions();
      for (const action of providerActions) expect(names).toContain(action);
      // App tabs stay reachable too (compact mode only hides the labels).
      for (const app of ["Claude Code", "Codex", "Gemini", "OpenCode"]) {
        expect([...names].some((n) => n.includes(app))).toBe(true);
      }
      if (width === 1280) expect(overflowed).toEqual([]);
      if (width === 1000) {
        // Lowest priority (sessions) goes first, prompts stays longest.
        expect(overflowed).toContain("sessionManager.title");
        expect(overflowed).not.toContain("prompts.manage");
      }
      if (width === 900) expect(overflowed.length).toBeGreaterThan(0);
      // Hiding follows priority: an action is only hidden once every
      // lower-priority action is.
      const byPriority = [
        "sessionManager.title",
        "skills.manage",
        "mcp.title",
        "prompts.manage",
      ];
      const hiddenFlags = byPriority.map((a) => overflowed.includes(a));
      expect(hiddenFlags).toEqual([...hiddenFlags].sort().reverse());
    },
  );

  it.each([1280, 1000, 900])(
    "keeps every skills-view action reachable by keyboard at %ipx",
    async (width) => {
      windowWidth = width;
      renderHeader("skills");
      const { names } = await keyboardReachableActions();
      for (const action of [
        "skills.restoreFromBackup.button",
        "skills.installFromZip.button",
        "skills.import",
        "skills.discover",
        "common.back",
      ]) {
        expect(names).toContain(action);
      }
    },
  );

  it("runs an overflowed action from the menu", async () => {
    windowWidth = 900;
    const props = makeProps("providers");
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <AppHeader {...props} />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    const more = await screen.findByTestId("header-overflow");
    more.focus();
    await user.keyboard("{Enter}");
    const item = await screen.findByRole("menuitem", {
      name: "sessionManager.title",
    });
    item.focus();
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(props.setCurrentView).toHaveBeenCalledWith("sessions"),
    );
  });
});

describe("computePriorityLayout (CCS-731)", () => {
  const items = [
    { id: "a", priority: 1 },
    { id: "b", priority: 3 },
    { id: "c", priority: 2 },
  ];
  const widths = { a: 30, b: 30, c: 30 };

  it("shows everything when it fits", () => {
    const layout = computePriorityLayout({
      available: 500,
      items,
      widths,
      moreWidth: 30,
      gap: 0,
      lead: { full: 300, compact: 100 },
    });
    expect([...layout.hidden]).toEqual([]);
    expect(layout.leadCompact).toBe(false);
  });

  it("compacts the lead before hiding actions", () => {
    const layout = computePriorityLayout({
      available: 300,
      items,
      widths,
      moreWidth: 30,
      gap: 0,
      lead: { full: 300, compact: 100 },
    });
    expect(layout.leadCompact).toBe(true);
    expect(layout.hidden.size).toBe(0);
  });

  it("hides the lowest priority first", () => {
    const layout = computePriorityLayout({
      available: 180,
      items,
      widths,
      moreWidth: 10,
      gap: 0,
      lead: { full: 300, compact: 100 },
    });
    expect([...layout.hidden]).toEqual(["b"]);
  });
});
