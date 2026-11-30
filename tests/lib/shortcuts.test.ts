import { describe, expect, it } from "vitest";
import {
  SHORTCUTS,
  formatShortcut,
  matchesShortcut,
  type ShortcutDefinition,
} from "@/lib/shortcuts";

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);

describe("shortcut registry (CCS-725)", () => {
  it("matches mod shortcuts with Ctrl or Cmd", () => {
    expect(
      matchesShortcut(key({ key: "k", ctrlKey: true }), "palette.open"),
    ).toBe(true);
    expect(
      matchesShortcut(key({ key: "K", metaKey: true }), "palette.open"),
    ).toBe(true);
    expect(matchesShortcut(key({ key: "k" }), "palette.open")).toBe(false);
    expect(
      matchesShortcut(
        key({ key: "k", ctrlKey: true, altKey: true }),
        "palette.open",
      ),
    ).toBe(false);
  });

  it("distinguishes Shift for letters but not for symbols", () => {
    const shiftF = key({ key: "F", ctrlKey: true, shiftKey: true });
    expect(matchesShortcut(shiftF, "search.open")).toBe(true);
    expect(matchesShortcut(shiftF, "providers.search")).toBe(false);
    expect(
      matchesShortcut(key({ key: "?", shiftKey: true }), "cheatSheet.open"),
    ).toBe(true);
    expect(
      matchesShortcut(key({ key: "?", ctrlKey: true }), "cheatSheet.open"),
    ).toBe(false);
  });

  it("formats labels per platform", () => {
    expect(formatShortcut("mod+k", false)).toBe("Ctrl+K");
    expect(formatShortcut("mod+shift+f", false)).toBe("Ctrl+Shift+F");
    expect(formatShortcut("mod+k", true)).toBe("⌘K");
    expect(formatShortcut("escape", false)).toBe("Esc");
  });

  it("has unique ids and no conflicting combos within a scope", () => {
    const ids = SHORTCUTS.map((s) => s.id);
    expect(new Set(ids).size).toBe(ids.length);
    const byScope = new Map<string, ShortcutDefinition[]>();
    for (const s of SHORTCUTS) {
      byScope.set(s.scope, [...(byScope.get(s.scope) ?? []), s]);
    }
    for (const defs of byScope.values()) {
      const combos = defs.flatMap((d) => d.keys);
      expect(new Set(combos).size).toBe(combos.length);
    }
  });
});
