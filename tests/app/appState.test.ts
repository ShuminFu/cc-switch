import { afterEach, describe, expect, it, vi } from "vitest";
import {
  APP_DISPLAY_ORDER,
  DEFAULT_VISIBLE_APPS,
  LAST_APP_STORAGE_KEY,
  LAST_VIEW_STORAGE_KEY,
  fallbackVisibleApp,
  persistView,
  readInitialApp,
  readInitialView,
  supportsSessions,
} from "@/app/appState";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

describe("appState (REF-20)", () => {
  it("restores a saved app and rejects unknown ones", () => {
    localStorage.setItem(LAST_APP_STORAGE_KEY, "codex");
    expect(readInitialApp()).toBe("codex");
    localStorage.setItem(LAST_APP_STORAGE_KEY, "notepad");
    expect(readInitialApp()).toBe("claude");
  });

  it("round-trips the view and rejects unknown ones", () => {
    persistView("mcp");
    expect(localStorage.getItem(LAST_VIEW_STORAGE_KEY)).toBe("mcp");
    expect(readInitialView()).toBe("mcp");
    localStorage.setItem(LAST_VIEW_STORAGE_KEY, "nowhere");
    expect(readInitialView()).toBe("providers");
  });

  it("falls back to defaults when storage throws", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(readInitialApp()).toBe("claude");
    expect(readInitialView()).toBe("providers");
    expect(() => persistView("mcp")).not.toThrow();
  });

  it("default visibility covers every app", () => {
    for (const app of APP_DISPLAY_ORDER) {
      expect(DEFAULT_VISIBLE_APPS[app], app).toBe(true);
    }
  });

  it("picks the first visible app in display order when the active one is hidden", () => {
    const visible = {
      ...DEFAULT_VISIBLE_APPS,
      claude: false,
      "claude-desktop": false,
    };
    expect(fallbackVisibleApp(visible, "claude")).toBe("codex");
    expect(fallbackVisibleApp(visible, "gemini")).toBeNull();
  });

  it("keeps the active app when everything is hidden", () => {
    const none = Object.fromEntries(
      APP_DISPLAY_ORDER.map((a) => [a, false]),
    ) as unknown as typeof DEFAULT_VISIBLE_APPS;
    expect(fallbackVisibleApp(none, "codex")).toBeNull();
  });

  it("session support is keyed on the shared feature app", () => {
    expect(supportsSessions("claude")).toBe(true);
    expect(supportsSessions("hermes")).toBe(true);
    // Claude Desktop is mapped to "claude" by the caller before this check.
    expect(supportsSessions("claude-desktop")).toBe(false);
  });
});
