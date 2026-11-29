import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import {
  DEFAULT_VISIBLE_APPS,
  parentView,
  useAppNavigation,
} from "@/hooks/useAppNavigation";
import { generateUniqueProviderCopyKey } from "@/hooks/useProviderPageActions";

const press = (init: KeyboardEventInit) =>
  act(() => {
    window.dispatchEvent(new KeyboardEvent("keydown", init));
  });

beforeEach(() => {
  localStorage.clear();
  document.body.innerHTML = "";
});

describe("useAppNavigation", () => {
  it("restores the last app and view and persists view changes", () => {
    localStorage.setItem("cc-switch-last-app", "codex");
    localStorage.setItem("cc-switch-last-view", "mcp");
    const { result } = renderHook(() => useAppNavigation(DEFAULT_VISIBLE_APPS));

    expect(result.current.activeApp).toBe("codex");
    expect(result.current.currentView).toBe("mcp");

    act(() => result.current.setCurrentView("prompts"));
    expect(localStorage.getItem("cc-switch-last-view")).toBe("prompts");
  });

  it("ignores invalid stored values", () => {
    localStorage.setItem("cc-switch-last-app", "nope");
    localStorage.setItem("cc-switch-last-view", "nowhere");
    const { result } = renderHook(() => useAppNavigation(DEFAULT_VISIBLE_APPS));
    expect(result.current.activeApp).toBe("claude");
    expect(result.current.currentView).toBe("providers");
  });

  it("maps Claude Desktop's shared features to Claude", () => {
    localStorage.setItem("cc-switch-last-app", "claude-desktop");
    const { result } = renderHook(() => useAppNavigation(DEFAULT_VISIBLE_APPS));
    expect(result.current.sharedFeatureApp).toBe("claude");
  });

  it("falls back to the first visible app when the active one is hidden", () => {
    localStorage.setItem("cc-switch-last-app", "claude");
    const visibleApps = {
      ...DEFAULT_VISIBLE_APPS,
      claude: false,
      "claude-desktop": false,
    };
    const { result } = renderHook(() => useAppNavigation(visibleApps));
    expect(result.current.activeApp).toBe("codex");
  });

  it("opens settings with Cmd/Ctrl+, and goes back with Escape", () => {
    const { result } = renderHook(() => useAppNavigation(DEFAULT_VISIBLE_APPS));

    press({ key: ",", ctrlKey: true });
    expect(result.current.currentView).toBe("settings");

    press({ key: "Escape" });
    expect(result.current.currentView).toBe("providers");

    act(() => result.current.setCurrentView("skillsDiscovery"));
    press({ key: "Escape" });
    expect(result.current.currentView).toBe("skills");
  });

  it("leaves Escape to an open dialog", () => {
    const { result } = renderHook(() => useAppNavigation(DEFAULT_VISIBLE_APPS));
    act(() => result.current.setCurrentView("mcp"));

    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("data-state", "open");
    document.body.appendChild(dialog);

    press({ key: "Escape" });
    expect(result.current.currentView).toBe("mcp");
  });

  it("knows each view's parent", () => {
    expect(parentView("skillsDiscovery")).toBe("skills");
    expect(parentView("sessions")).toBe("providers");
  });
});

describe("generateUniqueProviderCopyKey", () => {
  it("appends -copy and a counter until the key is free", () => {
    expect(generateUniqueProviderCopyKey("relay", ["relay"])).toBe(
      "relay-copy",
    );
    expect(
      generateUniqueProviderCopyKey("relay", [
        "relay",
        "relay-copy",
        "relay-copy-2",
      ]),
    ).toBe("relay-copy-3");
  });
});
