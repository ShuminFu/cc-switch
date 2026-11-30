/**
 * Central keyboard shortcut registry (CCS-725).
 *
 * Every shortcut the app handles is declared here once, so the `?` cheat
 * sheet and the command palette can list them and the handlers scattered
 * across the views match key events the same way.
 *
 * Key strings use `mod` for Cmd on macOS / Ctrl elsewhere, joined with `+`
 * (e.g. `mod+shift+f`). A single printable key such as `?` matches
 * regardless of the Shift state needed to type it.
 */

export type ShortcutScope =
  | "global"
  | "providers"
  | "providerForm"
  | "workspace"
  | "palette";

export type ShortcutId =
  | "palette.open"
  | "search.open"
  | "settings.open"
  | "cheatSheet.open"
  | "navigate.back"
  | "providers.search"
  | "presets.search"
  | "workspace.memorySearch"
  | "palette.run"
  | "palette.move";

export interface ShortcutDefinition {
  id: ShortcutId;
  /** Alternatives; any of them triggers the shortcut. */
  keys: readonly string[];
  /** i18n key of the description shown in the cheat sheet / palette. */
  labelKey: string;
  scope: ShortcutScope;
  /**
   * Fires even when focus is in a text field (modifier shortcuts). Plain
   * keys such as `?` must not steal typing.
   */
  allowInInputs?: boolean;
  /** Listed in the cheat sheet only; handled by a component (cmdk). */
  displayOnly?: boolean;
}

export const SHORTCUTS: readonly ShortcutDefinition[] = [
  {
    id: "palette.open",
    keys: ["mod+k"],
    labelKey: "shortcuts.openPalette",
    scope: "global",
    allowInInputs: true,
  },
  {
    id: "search.open",
    keys: ["mod+shift+f"],
    labelKey: "shortcuts.openSearch",
    scope: "global",
    allowInInputs: true,
  },
  {
    id: "settings.open",
    keys: ["mod+,"],
    labelKey: "shortcuts.openSettings",
    scope: "global",
    allowInInputs: true,
  },
  {
    id: "cheatSheet.open",
    keys: ["?"],
    labelKey: "shortcuts.openCheatSheet",
    scope: "global",
  },
  {
    id: "navigate.back",
    keys: ["escape"],
    labelKey: "shortcuts.back",
    scope: "global",
  },
  {
    id: "providers.search",
    keys: ["mod+f"],
    labelKey: "shortcuts.providerSearch",
    scope: "providers",
  },
  {
    id: "presets.search",
    keys: ["mod+f"],
    labelKey: "shortcuts.presetSearch",
    scope: "providerForm",
    allowInInputs: true,
  },
  {
    id: "workspace.memorySearch",
    keys: ["mod+f"],
    labelKey: "shortcuts.memorySearch",
    scope: "workspace",
    allowInInputs: true,
  },
  {
    id: "palette.move",
    keys: ["arrowup", "arrowdown"],
    labelKey: "shortcuts.paletteMove",
    scope: "palette",
    displayOnly: true,
  },
  {
    id: "palette.run",
    keys: ["enter"],
    labelKey: "shortcuts.paletteRun",
    scope: "palette",
    displayOnly: true,
  },
];

export const SHORTCUT_SCOPES: readonly ShortcutScope[] = [
  "global",
  "providers",
  "providerForm",
  "workspace",
  "palette",
];

const byId = new Map(SHORTCUTS.map((s) => [s.id, s]));

export function getShortcut(id: ShortcutId): ShortcutDefinition {
  const def = byId.get(id);
  if (!def) throw new Error(`Unknown shortcut ${id}`);
  return def;
}

export const isMacPlatform = (): boolean =>
  typeof navigator !== "undefined" &&
  /mac|iphone|ipad/i.test(navigator.platform || navigator.userAgent || "");

interface ParsedKeys {
  key: string;
  mod: boolean;
  shift: boolean;
  alt: boolean;
}

function parseKeys(combo: string): ParsedKeys {
  const parts = combo.toLowerCase().split("+");
  // "mod++" is not used; a trailing empty part would mean the "+" key.
  const key = parts[parts.length - 1];
  const mods = new Set(parts.slice(0, -1));
  return {
    key,
    mod: mods.has("mod"),
    shift: mods.has("shift"),
    alt: mods.has("alt"),
  };
}

function matchesCombo(event: KeyboardEvent, combo: string): boolean {
  const parsed = parseKeys(combo);
  const key = event.key?.toLowerCase();
  if (key !== parsed.key) return false;
  const mod = event.metaKey || event.ctrlKey;
  if (mod !== parsed.mod) return false;
  if (event.altKey !== parsed.alt) return false;
  // A printable symbol such as "?" already encodes Shift in event.key.
  const isSymbol = parsed.key.length === 1 && !/[a-z0-9]/.test(parsed.key);
  if (!isSymbol && event.shiftKey !== parsed.shift) return false;
  return true;
}

/** True when the keyboard event triggers the registered shortcut. */
export function matchesShortcut(event: KeyboardEvent, id: ShortcutId): boolean {
  return getShortcut(id).keys.some((combo) => matchesCombo(event, combo));
}

const KEY_LABELS: Record<string, string> = {
  escape: "Esc",
  enter: "Enter",
  arrowup: "↑",
  arrowdown: "↓",
};

/** Human-readable label for a key combo, e.g. `Ctrl+K` or `⌘K`. */
export function formatShortcut(combo: string, mac = isMacPlatform()): string {
  const { key, mod, shift, alt } = parseKeys(combo);
  const keyLabel =
    KEY_LABELS[key] ?? (key.length === 1 ? key.toUpperCase() : key);
  if (mac) {
    return `${mod ? "⌘" : ""}${alt ? "⌥" : ""}${shift ? "⇧" : ""}${keyLabel}`;
  }
  return [mod && "Ctrl", alt && "Alt", shift && "Shift", keyLabel]
    .filter(Boolean)
    .join("+");
}
