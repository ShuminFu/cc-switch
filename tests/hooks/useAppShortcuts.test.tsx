import { render, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AppId } from "@/lib/api";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import {
  resolveAppShortcut,
  useAppShortcuts,
  type AppShortcutContext,
  type AppShortcutEvent,
} from "@/hooks/useAppShortcuts";

const ALL_VISIBLE: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

const keyEvent = (
  overrides: Partial<AppShortcutEvent> = {},
): AppShortcutEvent => ({
  key: "",
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  isComposing: false,
  defaultPrevented: false,
  target: document.body,
  ...overrides,
});

const ctx = (
  overrides: Partial<AppShortcutContext> = {},
): AppShortcutContext => ({
  currentView: "providers",
  visibleAppIds: ALL_VISIBLE,
  dialogOpen: false,
  ...overrides,
});

const makeTarget = (tag: string, contentEditable = false) => {
  const el = document.createElement(tag);
  if (contentEditable) {
    el.contentEditable = "true";
    // jsdom does not derive isContentEditable from the attribute.
    Object.defineProperty(el, "isContentEditable", { value: true });
  }
  return el;
};

describe("resolveAppShortcut", () => {
  it.each([
    ["Cmd", { metaKey: true }],
    ["Ctrl", { ctrlKey: true }],
  ])("%s+, opens settings from any view", (_label, mod) => {
    expect(resolveAppShortcut(keyEvent({ key: ",", ...mod }), ctx())).toEqual({
      type: "openSettings",
    });
    expect(
      resolveAppShortcut(
        keyEvent({ key: ",", ...mod, target: makeTarget("input") }),
        ctx({ currentView: "mcp", dialogOpen: true }),
      ),
    ).toEqual({ type: "openSettings" });
  });

  it.each([
    ["Cmd+1", { key: "1", metaKey: true }, "claude"],
    ["Ctrl+2", { key: "2", ctrlKey: true }, "claude-desktop"],
    ["Cmd+8", { key: "8", metaKey: true }, "hermes"],
  ] as const)("%s selects the matching visible app", (_label, event, app) => {
    expect(resolveAppShortcut(keyEvent(event), ctx())).toEqual({
      type: "switchApp",
      app,
    });
  });

  it("maps digits onto visible apps only, skipping hidden ones", () => {
    const visibleAppIds: AppId[] = ["claude", "gemini", "hermes"];
    expect(
      resolveAppShortcut(
        keyEvent({ key: "2", ctrlKey: true }),
        ctx({ visibleAppIds }),
      ),
    ).toEqual({ type: "switchApp", app: "gemini" });
    expect(
      resolveAppShortcut(
        keyEvent({ key: "3", metaKey: true }),
        ctx({ visibleAppIds }),
      ),
    ).toEqual({ type: "switchApp", app: "hermes" });
  });

  it.each([
    ["beyond the visible apps", "4", ["claude", "codex", "gemini"]],
    ["9", "9", ALL_VISIBLE],
    ["0", "0", ALL_VISIBLE],
  ] as const)("ignores out-of-range digit (%s)", (_label, key, visible) => {
    expect(
      resolveAppShortcut(
        keyEvent({ key, ctrlKey: true }),
        ctx({ visibleAppIds: visible }),
      ),
    ).toBeNull();
  });

  it("ignores digits without a modifier or with alt/shift", () => {
    expect(resolveAppShortcut(keyEvent({ key: "2" }), ctx())).toBeNull();
    expect(
      resolveAppShortcut(
        keyEvent({ key: "2", ctrlKey: true, altKey: true }),
        ctx(),
      ),
    ).toBeNull();
    expect(
      resolveAppShortcut(
        keyEvent({ key: "2", metaKey: true, shiftKey: true }),
        ctx(),
      ),
    ).toBeNull();
  });

  it.each([
    ["an input", { target: makeTarget("input") }, {}],
    ["a textarea", { target: makeTarget("textarea") }, {}],
    ["contenteditable", { target: makeTarget("div", true) }, {}],
    ["IME composition", { isComposing: true }, {}],
    ["an open dialog", {}, { dialogOpen: true }],
    ["an already handled event", { defaultPrevented: true }, {}],
  ])("ignores app and add shortcuts during %s", (_label, event, context) => {
    for (const key of ["2", "n"]) {
      expect(
        resolveAppShortcut(
          keyEvent({ key, ctrlKey: true, ...event }),
          ctx(context),
        ),
      ).toBeNull();
    }
  });

  it("opens the add-provider dialog only in the providers view", () => {
    expect(
      resolveAppShortcut(keyEvent({ key: "n", metaKey: true }), ctx()),
    ).toEqual({ type: "addProvider" });
    expect(
      resolveAppShortcut(keyEvent({ key: "N", ctrlKey: true }), ctx()),
    ).toEqual({ type: "addProvider" });
    expect(
      resolveAppShortcut(
        keyEvent({ key: "n", metaKey: true }),
        ctx({ currentView: "settings" }),
      ),
    ).toBeNull();
  });

  it("only switches apps from the providers view, where the switcher lives", () => {
    expect(
      resolveAppShortcut(
        keyEvent({ key: "2", ctrlKey: true }),
        ctx({ currentView: "openclawEnv" }),
      ),
    ).toBeNull();
  });

  it("does not shadow Cmd/Ctrl+F", () => {
    expect(
      resolveAppShortcut(keyEvent({ key: "f", metaKey: true }), ctx()),
    ).toBeNull();
  });

  describe("Escape", () => {
    it("goes back from a secondary view", () => {
      expect(
        resolveAppShortcut(
          keyEvent({ key: "Escape" }),
          ctx({ currentView: "settings" }),
        ),
      ).toEqual({ type: "back" });
      expect(
        resolveAppShortcut(
          keyEvent({ key: "Escape" }),
          ctx({ currentView: "skillsDiscovery" }),
        ),
      ).toEqual({ type: "back" });
    });

    it.each([
      ["in the providers view", {}, { currentView: "providers" }],
      ["when already handled", { defaultPrevented: true }, {}],
      ["with a dialog open", {}, { dialogOpen: true }],
      ["while typing", { target: makeTarget("textarea") }, {}],
    ])("is ignored %s", (_label, event, context) => {
      expect(
        resolveAppShortcut(
          keyEvent({ key: "Escape", ...event }),
          ctx({ currentView: "mcp", ...context }),
        ),
      ).toBeNull();
    });
  });
});

describe("useAppShortcuts", () => {
  afterEach(() => {
    document.body.style.overflow = "";
    document.body.removeAttribute("data-scroll-locked");
  });

  const setup = (
    view = "providers",
    visibleAppIds: AppId[] = ALL_VISIBLE,
    isBlocked?: boolean,
  ) => {
    const handlers = {
      onOpenSettings: vi.fn(),
      onBack: vi.fn(),
      onSwitchApp: vi.fn(),
      onAddProvider: vi.fn(),
    };
    const currentViewRef = { current: view };
    const hook = renderHook(
      ({ blocked }: { blocked?: boolean }) =>
        useAppShortcuts({
          currentViewRef,
          visibleAppIds,
          ...handlers,
          isBlocked: blocked,
        }),
      { initialProps: { blocked: isBlocked } },
    );
    return { ...handlers, currentViewRef, ...hook };
  };

  const press = (init: KeyboardEventInit) => {
    const event = new KeyboardEvent("keydown", {
      bubbles: true,
      cancelable: true,
      ...init,
    });
    window.dispatchEvent(event);
    return event;
  };

  it("switches to the second visible app on Ctrl+2", () => {
    const { onSwitchApp } = setup("providers", ["claude", "codex", "hermes"]);

    const event = press({ key: "2", ctrlKey: true });

    expect(onSwitchApp).toHaveBeenCalledWith("codex");
    expect(event.defaultPrevented).toBe(true);
  });

  it("leaves unhandled keys untouched", () => {
    const { onSwitchApp } = setup("providers", ["claude"]);

    const event = press({ key: "5", ctrlKey: true });

    expect(onSwitchApp).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
  });

  it("reads the current view from the ref at key time", () => {
    const { onBack, onAddProvider, currentViewRef } = setup("providers");

    press({ key: "Escape" });
    expect(onBack).not.toHaveBeenCalled();

    currentViewRef.current = "prompts";
    press({ key: "Escape" });
    expect(onBack).toHaveBeenCalledTimes(1);

    press({ key: "n", metaKey: true });
    expect(onAddProvider).not.toHaveBeenCalled();
  });

  it("opens settings and adds providers via their handlers", () => {
    const { onOpenSettings, onAddProvider } = setup();

    press({ key: ",", metaKey: true });
    press({ key: "n", ctrlKey: true });

    expect(onOpenSettings).toHaveBeenCalledTimes(1);
    expect(onAddProvider).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["a full-screen panel", () => (document.body.style.overflow = "hidden")],
    [
      "a Radix modal",
      () => document.body.setAttribute("data-scroll-locked", "1"),
    ],
  ])("ignores shortcuts while %s is open", (_label, open) => {
    const { onSwitchApp, onAddProvider } = setup();
    open();

    press({ key: "2", ctrlKey: true });
    press({ key: "n", ctrlKey: true });

    expect(onSwitchApp).not.toHaveBeenCalled();
    expect(onAddProvider).not.toHaveBeenCalled();
  });

  it("ignores shortcuts while the caller reports an open panel", () => {
    const { onSwitchApp, onAddProvider, onOpenSettings, rerender } = setup(
      "providers",
      ALL_VISIBLE,
      true,
    );
    expect(document.body.style.overflow).toBe("");

    press({ key: "2", ctrlKey: true });
    press({ key: "n", ctrlKey: true });
    expect(onSwitchApp).not.toHaveBeenCalled();
    expect(onAddProvider).not.toHaveBeenCalled();

    // Opening settings stays available, as with any other modal layer
    press({ key: ",", ctrlKey: true });
    expect(onOpenSettings).toHaveBeenCalledTimes(1);

    rerender({ blocked: false });
    press({ key: "2", ctrlKey: true });
    expect(onSwitchApp).toHaveBeenCalledWith("claude-desktop");
  });

  it("stays blocked after a nested full-screen panel closes", () => {
    const { onSwitchApp, onAddProvider } = setup();
    const panels = (innerMounted: boolean) => (
      <FullScreenPanel isOpen title="edit provider" onClose={() => {}}>
        {innerMounted && (
          <FullScreenPanel isOpen title="speed test" onClose={() => {}}>
            inner
          </FullScreenPanel>
        )}
      </FullScreenPanel>
    );
    const { rerender } = render(panels(true));
    rerender(panels(false));

    press({ key: "2", ctrlKey: true });
    press({ key: "n", ctrlKey: true });

    expect(onSwitchApp).not.toHaveBeenCalled();
    expect(onAddProvider).not.toHaveBeenCalled();
  });

  it("removes the listener on unmount", () => {
    const { onSwitchApp, unmount } = setup();
    unmount();

    press({ key: "1", metaKey: true });

    expect(onSwitchApp).not.toHaveBeenCalled();
  });
});
