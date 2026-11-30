import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  readSavedView,
  useViewNavigation,
  VIEW_STORAGE_KEY,
} from "@/hooks/useViewNavigation";
import { getParentView, isView, VIEW_IDS } from "@/components/app/views";

const pressKey = (init: KeyboardEventInit, target?: HTMLElement) => {
  const event = new KeyboardEvent("keydown", {
    bubbles: true,
    cancelable: true,
    ...init,
  });
  act(() => {
    (target ?? window).dispatchEvent(event);
  });
  return event;
};

describe("view registry metadata", () => {
  it("recognises only registered views", () => {
    for (const id of VIEW_IDS) expect(isView(id)).toBe(true);
    expect(isView("agents")).toBe(false);
    expect(isView(null)).toBe(false);
    expect(isView(42)).toBe(false);
  });

  it("returns skills as the parent of skills discovery", () => {
    expect(getParentView("skillsDiscovery")).toBe("skills");
    expect(getParentView("mcp")).toBe("providers");
  });
});

describe("readSavedView", () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => vi.restoreAllMocks());

  it("restores a saved view", () => {
    localStorage.setItem(VIEW_STORAGE_KEY, "mcp");
    expect(readSavedView()).toBe("mcp");
  });

  it("falls back to providers when nothing is saved", () => {
    expect(readSavedView()).toBe("providers");
  });

  it("ignores unknown or removed views", () => {
    localStorage.setItem(VIEW_STORAGE_KEY, "agents");
    expect(readSavedView()).toBe("providers");
    localStorage.setItem(VIEW_STORAGE_KEY, "");
    expect(readSavedView()).toBe("providers");
  });

  it("falls back to providers when storage is unavailable", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(readSavedView()).toBe("providers");
  });
});

describe("useViewNavigation", () => {
  beforeEach(() => {
    localStorage.clear();
    document.body.style.overflow = "";
  });
  afterEach(() => vi.restoreAllMocks());

  it("restores the saved view and persists navigation", () => {
    localStorage.setItem(VIEW_STORAGE_KEY, "prompts");
    const { result } = renderHook(() => useViewNavigation());
    expect(result.current.currentView).toBe("prompts");
    expect(result.current.isDefaultView).toBe(false);

    act(() => result.current.navigate("sessions"));
    expect(result.current.currentView).toBe("sessions");
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe("sessions");
  });

  it("replaces an unknown saved view with the default view", () => {
    localStorage.setItem(VIEW_STORAGE_KEY, "removedView");
    const { result } = renderHook(() => useViewNavigation());
    expect(result.current.currentView).toBe("providers");
    expect(result.current.isDefaultView).toBe(true);
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe("providers");
  });

  it("keeps working when storage writes fail", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("quota");
    });
    const { result } = renderHook(() => useViewNavigation());
    act(() => result.current.navigate("mcp"));
    expect(result.current.currentView).toBe("mcp");
  });

  it("goes back one level", () => {
    const { result } = renderHook(() => useViewNavigation());
    act(() => result.current.navigate("skillsDiscovery"));
    act(() => result.current.goBack());
    expect(result.current.currentView).toBe("skills");
    act(() => result.current.goBack());
    expect(result.current.currentView).toBe("providers");
  });

  it("opens settings with Cmd/Ctrl+comma", () => {
    const { result } = renderHook(() => useViewNavigation());
    const event = pressKey({ key: ",", ctrlKey: true });
    expect(event.defaultPrevented).toBe(true);
    expect(result.current.currentView).toBe("settings");
  });

  it("goes back on Escape", () => {
    const { result } = renderHook(() => useViewNavigation());
    act(() => result.current.navigate("skillsDiscovery"));
    pressKey({ key: "Escape" });
    expect(result.current.currentView).toBe("skills");
    pressKey({ key: "Escape" });
    expect(result.current.currentView).toBe("providers");
    const event = pressKey({ key: "Escape" });
    expect(event.defaultPrevented).toBe(false);
    expect(result.current.currentView).toBe("providers");
  });

  it("leaves Escape to open dialogs and text inputs", () => {
    const { result } = renderHook(() => useViewNavigation());
    act(() => result.current.navigate("mcp"));

    document.body.style.overflow = "hidden";
    pressKey({ key: "Escape" });
    expect(result.current.currentView).toBe("mcp");
    document.body.style.overflow = "";

    const input = document.createElement("input");
    document.body.appendChild(input);
    pressKey({ key: "Escape" }, input);
    expect(result.current.currentView).toBe("mcp");
    input.remove();

    pressKey({ key: "a" });
    expect(result.current.currentView).toBe("mcp");
  });

  it("stops listening after unmount", () => {
    const { result, unmount } = renderHook(() => useViewNavigation());
    unmount();
    pressKey({ key: ",", metaKey: true });
    expect(result.current.currentView).toBe("providers");
  });
});
