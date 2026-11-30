/**
 * Mini switcher hotkey (CCS-729): configurable and conflict-checked.
 */
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  RESERVED_HOTKEYS,
  eventToAccelerator,
  findHotkeyConflict,
  normalizeAccelerator,
} from "@/lib/hotkey";
import { SHORTCUTS } from "@/lib/shortcuts";

const key = (
  code: string,
  mods: Partial<
    Record<"ctrlKey" | "metaKey" | "altKey" | "shiftKey", boolean>
  > = {},
) => ({
  code,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

function rustList(name: string): string[] {
  const source = fs.readFileSync(
    path.resolve(__dirname, "../../src-tauri/src/mini_switcher.rs"),
    "utf8",
  );
  const start = source.indexOf(`pub const ${name}: &[&str] = &[`);
  expect(start, name).toBeGreaterThan(-1);
  const body = source.slice(start, source.indexOf("];", start));
  return Array.from(body.matchAll(/"([^"]+)"/g), (m) => m[1]);
}

describe("mini switcher hotkey", () => {
  it("records a key press as an accelerator", () => {
    expect(
      eventToAccelerator(key("Space", { ctrlKey: true, shiftKey: true })),
    ).toBe("CmdOrCtrl+Shift+Space");
    expect(
      eventToAccelerator(key("KeyP", { metaKey: true, altKey: true })),
    ).toBe("CmdOrCtrl+Alt+P");
    expect(eventToAccelerator(key("Digit3", { altKey: true }))).toBe("Alt+3");
    expect(eventToAccelerator(key("F9", { ctrlKey: true }))).toBe(
      "CmdOrCtrl+F9",
    );
    // Only a modifier held so far.
    expect(eventToAccelerator(key("ShiftLeft", { shiftKey: true }))).toBe(null);
  });

  it("normalizes aliases and modifier order", () => {
    expect(normalizeAccelerator("shift+ctrl+space")).toBe(
      "CmdOrCtrl+Shift+Space",
    );
    expect(normalizeAccelerator("Option+Command+k")).toBe("CmdOrCtrl+Alt+K");
    expect(normalizeAccelerator("Hyper+K")).toBe(null);
  });

  it("accepts a free combo", () => {
    expect(findHotkeyConflict("CmdOrCtrl+Shift+Space")).toBe(null);
    expect(findHotkeyConflict("Alt+Shift+P")).toBe(null);
  });

  it("rejects combos without a real modifier", () => {
    expect(findHotkeyConflict("Shift+K")).toEqual({ kind: "needsModifier" });
    expect(findHotkeyConflict("F5")).toEqual({ kind: "needsModifier" });
    expect(findHotkeyConflict("")).toEqual({ kind: "invalid" });
  });

  it("rejects every modifier shortcut of the app's registry", () => {
    expect(findHotkeyConflict("CmdOrCtrl+K")).toEqual({
      kind: "app",
      shortcutId: "palette.open",
    });
    expect(findHotkeyConflict("Ctrl+Shift+F")).toEqual({
      kind: "app",
      shortcutId: "search.open",
    });
    expect(findHotkeyConflict("CmdOrCtrl+,")).toEqual({
      kind: "app",
      shortcutId: "settings.open",
    });
  });

  it("rejects reserved system combos", () => {
    for (const hotkey of RESERVED_HOTKEYS) {
      expect(findHotkeyConflict(hotkey), hotkey).toEqual({ kind: "reserved" });
    }
  });

  it("matches the backend's conflict lists", () => {
    expect(rustList("RESERVED_HOTKEYS")).toEqual([...RESERVED_HOTKEYS]);
    // Every modifier shortcut of the registry is refused by the backend too.
    const registryHotkeys = new Set(
      SHORTCUTS.flatMap((s) => s.keys)
        .filter((k) => k.startsWith("mod+"))
        .map((k) =>
          normalizeAccelerator(
            k
              .split("+")
              .map((p) => (p === "mod" ? "CmdOrCtrl" : p))
              .join("+"),
          ),
        ),
    );
    const backend = new Set(
      rustList("APP_SHORTCUT_HOTKEYS").map((h) => normalizeAccelerator(h)),
    );
    expect(backend).toEqual(registryHotkeys);
  });
});
