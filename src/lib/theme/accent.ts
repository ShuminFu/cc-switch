/**
 * Accent colour helpers (CCS-732): the user's accent replaces the
 * `--primary` / `--ring` tokens, and the text colour on it is picked for
 * the best WCAG contrast.
 */

export interface Rgb {
  r: number;
  g: number;
  b: number;
}

export function parseHex(hex: string): Rgb | null {
  const match = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(hex.trim());
  if (!match) return null;
  let value = match[1];
  if (value.length === 3) {
    value = value
      .split("")
      .map((c) => c + c)
      .join("");
  }
  const num = Number.parseInt(value, 16);
  return { r: (num >> 16) & 255, g: (num >> 8) & 255, b: num & 255 };
}

/** "h s% l%" as used by the CSS tokens. */
export function rgbToHslToken({ r, g, b }: Rgb): string {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0);
    else if (max === gn) h = (bn - rn) / d + 2;
    else h = (rn - gn) / d + 4;
    h *= 60;
  }
  const round = (n: number) => Math.round(n * 10) / 10;
  return `${round(h)} ${round(s * 100)}% ${round(l * 100)}%`;
}

/** Parses an "h s% l%" token back to RGB (0–255). */
export function hslTokenToRgb(token: string): Rgb {
  const [h, s, l] = token.replace(/%/g, "").trim().split(/\s+/).map(Number);
  const sn = s / 100;
  const ln = l / 100;
  const k = (n: number) => (n + h / 30) % 12;
  const a = sn * Math.min(ln, 1 - ln);
  const f = (n: number) =>
    ln - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return {
    r: Math.round(f(0) * 255),
    g: Math.round(f(8) * 255),
    b: Math.round(f(4) * 255),
  };
}

export function relativeLuminance({ r, g, b }: Rgb): number {
  const channel = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

export function contrastRatio(a: Rgb, b: Rgb): number {
  const la = relativeLuminance(a);
  const lb = relativeLuminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

export const LIGHT_TEXT_TOKEN = "0 0% 100%";
export const DARK_TEXT_TOKEN = "0 0% 0%";

export interface AccentTokens {
  primary: string;
  primaryForeground: string;
}

/** Tokens for an accent colour, or null when the value is not a hex colour. */
export function accentTokens(hex: string): AccentTokens | null {
  const rgb = parseHex(hex);
  if (!rgb) return null;
  const light = hslTokenToRgb(LIGHT_TEXT_TOKEN);
  const dark = hslTokenToRgb(DARK_TEXT_TOKEN);
  return {
    primary: rgbToHslToken(rgb),
    primaryForeground:
      contrastRatio(rgb, light) >= contrastRatio(rgb, dark)
        ? LIGHT_TEXT_TOKEN
        : DARK_TEXT_TOKEN,
  };
}
