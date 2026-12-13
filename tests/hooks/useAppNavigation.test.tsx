import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { VisibleApps } from "@/types";
import {
  APP_STORAGE_KEY,
  VIEW_STORAGE_KEY,
  firstVisibleApp,
  isViewAvailable,
  parentView,
  useAppNavigation,
} from "@/hooks/useAppNavigation";

const ALL_VISIBLE: VisibleApps = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
};

const pressKey = (init: KeyboardEventInit, target: EventTarget = window) => {
  const event = new KeyboardEvent("keydown", {
    bubbles: true,
    cancelable: true,
    ...init,
  });
  act(() => {
    target.dispatchEvent(event);
  });
  return event;
};

describe("useAppNavigation", () => {
  beforeEach(() => {
    localStorage.clear();
    document.body.style.overflow = "";
  });

  afterEach(() => {
    localStorage.clear();
    document.body.style.overflow = "";
  });

  it("restores the persisted app and view and persists view changes", () => {
    localStorage.setItem(APP_STORAGE_KEY, "codex");
    localStorage.setItem(VIEW_STORAGE_KEY, "mcp");

    const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
    expect(result.current.activeApp).toBe("codex");
    expect(result.current.currentView).toBe("mcp");

    act(() => result.current.setCurrentView("prompts"));
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe("prompts");
  });

  it("ignores unknown persisted values", () => {
    localStorage.setItem(APP_STORAGE_KEY, "not-an-app");
    localStorage.setItem(VIEW_STORAGE_KEY, "not-a-view");

    const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
    expect(result.current.activeApp).toBe("claude");
    expect(result.current.currentView).toBe("providers");
  });

  describe("view fallback", () => {
    it("falls back to providers when the restored view does not fit the app", () => {
      localStorage.setItem(APP_STORAGE_KEY, "claude");
      localStorage.setItem(VIEW_STORAGE_KEY, "openclawEnv");

      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      expect(result.current.currentView).toBe("providers");
    });

    it("falls back to providers when switching to an app without the view", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      act(() => result.current.setCurrentView("prompts"));
      expect(result.current.currentView).toBe("prompts");

      act(() => result.current.setActiveApp("openclaw"));
      expect(result.current.currentView).toBe("providers");
    });

    it("keeps views every app supports, such as sessions", () => {
      localStorage.setItem(APP_STORAGE_KEY, "hermes");
      localStorage.setItem(VIEW_STORAGE_KEY, "sessions");

      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      expect(result.current.currentView).toBe("sessions");
    });

    it("switches away from an app that becomes hidden", () => {
      localStorage.setItem(APP_STORAGE_KEY, "codex");
      const { result, rerender } = renderHook(
        ({ visible }) => useAppNavigation(visible),
        { initialProps: { visible: ALL_VISIBLE } },
      );
      expect(result.current.activeApp).toBe("codex");

      rerender({
        visible: { ...ALL_VISIBLE, claude: false, codex: false },
      });
      expect(result.current.activeApp).toBe("claude-desktop");
    });
  });

  describe("hotkeys", () => {
    it("Ctrl/Cmd+, opens Settings on the General tab even after another tab was used", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));

      act(() => result.current.openSettings("about"));
      expect(result.current.settingsDefaultTab).toBe("about");
      act(() => result.current.setCurrentView("providers"));

      const event = pressKey({ key: ",", ctrlKey: true });
      expect(event.defaultPrevented).toBe(true);
      expect(result.current.currentView).toBe("settings");
      expect(result.current.settingsDefaultTab).toBe("general");

      act(() => result.current.setCurrentView("providers"));
      pressKey({ key: ",", metaKey: true });
      expect(result.current.currentView).toBe("settings");
    });

    it("Escape goes back to the parent view", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));

      act(() => result.current.setCurrentView("skillsDiscovery"));
      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("skills");

      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("providers");

      const event = pressKey({ key: "Escape" });
      expect(event.defaultPrevented).toBe(false);
      expect(result.current.currentView).toBe("providers");
    });

    it("Escape is left to open modals and text inputs", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      act(() => result.current.setCurrentView("mcp"));

      document.body.style.overflow = "hidden";
      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("mcp");
      document.body.style.overflow = "";

      const input = document.createElement("input");
      document.body.appendChild(input);
      pressKey({ key: "Escape" }, input);
      expect(result.current.currentView).toBe("mcp");
      input.remove();

      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("providers");
    });

    it("removes the key listener on unmount", () => {
      const removeSpy = vi.spyOn(window, "removeEventListener");
      const { unmount } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      unmount();
      expect(removeSpy).toHaveBeenCalledWith("keydown", expect.any(Function));
      removeSpy.mockRestore();
    });
  });
});

describe("navigation helpers", () => {
  it("parentView maps skills discovery to skills and everything else to providers", () => {
    expect(parentView("skillsDiscovery")).toBe("skills");
    expect(parentView("mcp")).toBe("providers");
    expect(parentView("settings")).toBe("providers");
  });

  it("firstVisibleApp follows APP_IDS order", () => {
    expect(firstVisibleApp(ALL_VISIBLE)).toBe("claude");
    expect(
      firstVisibleApp({
        ...ALL_VISIBLE,
        claude: false,
        "claude-desktop": false,
        codex: false,
      }),
    ).toBe("gemini");
    expect(
      firstVisibleApp(
        Object.fromEntries(
          Object.keys(ALL_VISIBLE).map((k) => [k, false]),
        ) as unknown as VisibleApps,
      ),
    ).toBe("claude");
  });

  it("isViewAvailable uses app capabilities", () => {
    expect(isViewAvailable("providers", "openclaw")).toBe(true);
    expect(isViewAvailable("skills", "openclaw")).toBe(false);
    expect(isViewAvailable("skills", "hermes")).toBe(true);
    expect(isViewAvailable("hermesMemory", "hermes")).toBe(true);
    expect(isViewAvailable("hermesMemory", "claude")).toBe(false);
    expect(isViewAvailable("workspace", "openclaw")).toBe(true);
    expect(isViewAvailable("sessions", "claude-desktop")).toBe(true);
    expect(isViewAvailable("prompts", "claude-desktop")).toBe(true);
  });
});
