/**
 * Global hotkey for the mini switcher window (CCS-729).
 *
 * Hotkeys are stored as Tauri accelerators (`CmdOrCtrl+Shift+Space`). The
 * settings recorder turns a key press into one, and `findHotkeyConflict`
 * rejects combos the app already uses (the shortcut registry in
 * `shortcuts.ts`) or the system reserves, before the backend tries to
 * register it (the backend repeats the check and also reports combos held
 * by another application).
 */
import { SHORTCUTS, type ShortcutId } from "@/lib/shortcuts";

/** System combos a global hotkey must never take (mirrors the backend). */
export const RESERVED_HOTKEYS: readonly string[] = [
  "CmdOrCtrl+Q",
  "CmdOrCtrl+W",
  "CmdOrCtrl+C",
  "CmdOrCtrl+V",
  "CmdOrCtrl+X",
  "CmdOrCtrl+Z",
  "CmdOrCtrl+A",
  "CmdOrCtrl+S",
  "CmdOrCtrl+Tab",
  "Alt+Tab",
  "Alt+F4",
  "Alt+Space",
];

export type HotkeyConflict =
  | { kind: "invalid" }
  | { kind: "needsModifier" }
  | { kind: "app"; shortcutId: ShortcutId }
  | { kind: "reserved" };

const MODIFIER_ORDER = ["CmdOrCtrl", "Alt", "Shift", "Super"] as const;

const CODE_KEYS: Record<string, string> = {
  Space: "Space",
  Enter: "Enter",
  Tab: "Tab",
  Backspace: "Backspace",
  Delete: "Delete",
  Escape: "Escape",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Semicolon: ";",
  Quote: "'",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Minus: "-",
  Equal: "=",
  Backquote: "`",
};

/** The key part of an accelerator for a `KeyboardEvent.code`. */
function keyFromCode(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  return CODE_KEYS[code] ?? null;
}

/**
 * Accelerator for a key press, or null while only modifiers are held.
 * Cmd (macOS) and Ctrl (elsewhere) both become `CmdOrCtrl`.
 */
export function eventToAccelerator(
  event: Pick<
    KeyboardEvent,
    "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
  >,
): string | null {
  const key = keyFromCode(event.code);
  if (!key) return null;
  const mods: string[] = [];
  if (event.ctrlKey || event.metaKey) mods.push("CmdOrCtrl");
  if (event.altKey) mods.push("Alt");
  if (event.shiftKey) mods.push("Shift");
  return [...mods, key].join("+");
}

interface ParsedAccelerator {
  mods: Set<string>;
  key: string;
}

function parseAccelerator(accelerator: string): ParsedAccelerator | null {
  const parts = accelerator
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  if (parts.length === 0) return null;
  const mods = new Set<string>();
  for (const raw of parts.slice(0, -1)) {
    const lower = raw.toLowerCase();
    if (
      [
        "cmdorctrl",
        "commandorcontrol",
        "ctrl",
        "control",
        "cmd",
        "command",
      ].includes(lower)
    )
      mods.add("CmdOrCtrl");
    else if (["alt", "option"].includes(lower)) mods.add("Alt");
    else if (lower === "shift") mods.add("Shift");
    else if (["super", "meta"].includes(lower)) mods.add("Super");
    else return null;
  }
  const key = parts[parts.length - 1];
  if (key.length === 1 || keyFromCode(key) || /^F\d{1,2}$/.test(key)) {
    return { mods, key: key.length === 1 ? key.toUpperCase() : key };
  }
  const known = Object.values(CODE_KEYS).find(
    (k) => k.toLowerCase() === key.toLowerCase(),
  );
  return known ? { mods, key: known } : null;
}

/** Canonical form (`CmdOrCtrl+Alt+Shift+Super+Key`), or null if invalid. */
export function normalizeAccelerator(accelerator: string): string | null {
  const parsed = parseAccelerator(accelerator);
  if (!parsed) return null;
  return [...MODIFIER_ORDER.filter((m) => parsed.mods.has(m)), parsed.key].join(
    "+",
  );
}

/** The registry combo (`mod+shift+k`) an accelerator corresponds to. */
function toRegistryCombo(parsed: ParsedAccelerator): string {
  const parts: string[] = [];
  if (parsed.mods.has("CmdOrCtrl")) parts.push("mod");
  if (parsed.mods.has("Alt")) parts.push("alt");
  if (parsed.mods.has("Shift")) parts.push("shift");
  return [...parts, parsed.key.toLowerCase()].join("+");
}

function registryComboKey(combo: string): string {
  const parts = combo.toLowerCase().split("+");
  const key = parts.pop() ?? "";
  const mods = ["mod", "alt", "shift"].filter((m) => parts.includes(m));
  return [...mods, key].join("+");
}

/** Why `accelerator` cannot be the global hotkey, or null if it can. */
export function findHotkeyConflict(accelerator: string): HotkeyConflict | null {
  const parsed = parseAccelerator(accelerator);
  if (!parsed) return { kind: "invalid" };
  if (
    !parsed.mods.has("CmdOrCtrl") &&
    !parsed.mods.has("Alt") &&
    !parsed.mods.has("Super")
  ) {
    return { kind: "needsModifier" };
  }
  const combo = toRegistryCombo(parsed);
  if (!parsed.mods.has("Super")) {
    for (const shortcut of SHORTCUTS) {
      if (shortcut.keys.some((k) => registryComboKey(k) === combo)) {
        return { kind: "app", shortcutId: shortcut.id };
      }
    }
  }
  const normalized = normalizeAccelerator(accelerator);
  if (RESERVED_HOTKEYS.some((r) => normalizeAccelerator(r) === normalized)) {
    return { kind: "reserved" };
  }
  return null;
}
