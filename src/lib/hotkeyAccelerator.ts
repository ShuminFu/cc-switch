/**
 * AX-03: turn a keydown into an accelerator string the backend's
 * global-shortcut parser accepts (`CmdOrCtrl+Shift+Space`), and back into a
 * label for display.
 */

export const DEFAULT_PALETTE_HOTKEY = "CmdOrCtrl+Shift+Space";

const NAMED_CODES: Record<string, string> = {
  Space: "Space",
  Enter: "Enter",
  Tab: "Tab",
  Backquote: "Backquote",
  Minus: "Minus",
  Equal: "Equal",
  BracketLeft: "BracketLeft",
  BracketRight: "BracketRight",
  Backslash: "Backslash",
  Semicolon: "Semicolon",
  Quote: "Quote",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
  ArrowUp: "ArrowUp",
  ArrowDown: "ArrowDown",
  ArrowLeft: "ArrowLeft",
  ArrowRight: "ArrowRight",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Insert: "Insert",
  Delete: "Delete",
};

/** Main key of a `KeyboardEvent.code`, or null for modifiers/unknown keys. */
export function keyFromCode(code: string): string | null {
  const letter = /^Key([A-Z])$/.exec(code);
  if (letter) return letter[1];
  const digit = /^Digit([0-9])$/.exec(code);
  if (digit) return digit[1];
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  return NAMED_CODES[code] ?? null;
}

export interface HotkeyEventLike {
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/**
 * Accelerator for a keydown, or null while only modifiers are held or no
 * Ctrl/Cmd/Alt is part of it (a global shortcut must not eat typing).
 * The platform's primary modifier (Cmd on macOS, Ctrl elsewhere) becomes
 * `CmdOrCtrl`.
 */
export function acceleratorFromEvent(
  event: HotkeyEventLike,
  isMac: boolean,
): string | null {
  const key = keyFromCode(event.code);
  if (!key) return null;
  const primary = isMac ? event.metaKey : event.ctrlKey;
  const secondary = isMac ? event.ctrlKey : event.metaKey;
  if (!primary && !secondary && !event.altKey) return null;
  const parts: string[] = [];
  if (primary) parts.push("CmdOrCtrl");
  if (secondary) parts.push(isMac ? "Ctrl" : "Super");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  parts.push(key);
  return parts.join("+");
}

/** `CmdOrCtrl+Shift+Space` → `⌘⇧Space` on macOS, `Ctrl+Shift+Space` elsewhere. */
export function formatAccelerator(accelerator: string, isMac: boolean): string {
  const parts = accelerator.split("+");
  if (isMac) {
    const symbols: Record<string, string> = {
      CmdOrCtrl: "⌘",
      Cmd: "⌘",
      Super: "⌘",
      Ctrl: "⌃",
      Alt: "⌥",
      Shift: "⇧",
    };
    return parts.map((p) => symbols[p] ?? p).join("");
  }
  return parts.map((p) => (p === "CmdOrCtrl" ? "Ctrl" : p)).join("+");
}
