/**
 * UX-10: colour maths for the high-contrast theme and the accent picker.
 * Colours are the app's CSS-variable form, `"<h> <s>% <l>%"` (shadcn).
 * Contrast follows WCAG 2.x (relative luminance, ratio (L1+0.05)/(L2+0.05)).
 */

export interface Hsl {
  h: number;
  s: number;
  l: number;
}

/** Minimum contrast for text in high-contrast mode (WCAG AAA). */
export const HIGH_CONTRAST_MIN = 7;

export function parseHsl(value: string): Hsl {
  const m = value.trim().match(/^(-?[\d.]+)(?:deg)?\s+([\d.]+)%\s+([\d.]+)%$/);
  if (!m) throw new Error(`not an HSL triple: ${value}`);
  return { h: Number(m[1]), s: Number(m[2]), l: Number(m[3]) };
}

export function formatHsl({ h, s, l }: Hsl): string {
  const r = (n: number) => Math.round(n * 10) / 10;
  return `${r(h)} ${r(s)}% ${r(l)}%`;
}

export function hslToRgb({ h, s, l }: Hsl): [number, number, number] {
  const sat = s / 100;
  const light = l / 100;
  const k = (n: number) => (n + h / 30) % 12;
  const a = sat * Math.min(light, 1 - light);
  const f = (n: number) =>
    light - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [f(0) * 255, f(8) * 255, f(4) * 255];
}

export function hexToHsl(hex: string): Hsl {
  const m = hex.trim().match(/^#?([0-9a-f]{6})$/i);
  if (!m) throw new Error(`not a hex colour: ${hex}`);
  const n = parseInt(m[1], 16);
  const r = ((n >> 16) & 255) / 255;
  const g = ((n >> 8) & 255) / 255;
  const b = (n & 255) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h *= 60;
  }
  return { h, s: s * 100, l: l * 100 };
}

export function relativeLuminance(rgb: [number, number, number]): number {
  const [r, g, b] = rgb.map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrastRatio(a: Hsl, b: Hsl): number {
  const la = relativeLuminance(hslToRgb(a));
  const lb = relativeLuminance(hslToRgb(b));
  const [hi, lo] = la > lb ? [la, lb] : [lb, la];
  return (hi + 0.05) / (lo + 0.05);
}

const WHITE: Hsl = { h: 0, s: 0, l: 100 };
const BLACK: Hsl = { h: 0, s: 0, l: 0 };

/** White or black, whichever reads better on `bg`. */
export function readableOn(bg: Hsl): Hsl {
  return contrastRatio(WHITE, bg) >= contrastRatio(BLACK, bg) ? WHITE : BLACK;
}

export interface AccentColors {
  primary: Hsl;
  primaryForeground: Hsl;
}

/**
 * Accent colours for a page background. With `minContrast`, the accent's
 * lightness is moved (darker on light backgrounds, lighter on dark ones)
 * until both the accent against the background (links, focus rings) and the
 * text on the accent (buttons) reach the ratio. Hue and saturation stay.
 */
export function accentFor(
  accent: Hsl,
  background: Hsl,
  minContrast?: number,
): AccentColors {
  if (!minContrast) {
    return { primary: accent, primaryForeground: readableOn(accent) };
  }
  const darkBackground = relativeLuminance(hslToRgb(background)) < 0.5;
  const foreground = darkBackground ? BLACK : WHITE;
  // A small margin so rounding in formatHsl cannot drop below the minimum.
  const target = minContrast + 0.1;
  let candidate = { ...accent };
  for (let i = 0; i <= 100; i++) {
    if (
      contrastRatio(candidate, background) >= target &&
      contrastRatio(foreground, candidate) >= target
    ) {
      return { primary: candidate, primaryForeground: foreground };
    }
    const l = darkBackground ? candidate.l + 1 : candidate.l - 1;
    candidate = { ...candidate, l: Math.max(0, Math.min(100, l)) };
  }
  // Unreachable for pure black/white backgrounds; fall back to plain text.
  return {
    primary: readableOn(background),
    primaryForeground: background,
  };
}
