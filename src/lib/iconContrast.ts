/**
 * Contrast helpers for provider icon colors.
 *
 * Monochrome provider icons are inline SVGs drawn with `fill="currentColor"`,
 * so the stored iconColor becomes their only color. A black/near-black color
 * is invisible on the dark-theme icon tile (`bg-muted`, see index.css `.dark`
 * `--muted: 240 5% 18%`), so such colors must fall back to the foreground.
 */

type Rgb = [number, number, number];

/** Dark-theme `--muted` (hsl(240 5% 18%)), the icon tile background. */
export const DARK_MUTED_BACKGROUND = "hsl(240 5% 18%)";

/** WCAG 1.4.11 minimum contrast for graphical objects. */
export const MIN_ICON_CONTRAST = 3;

function hslToRgb(h: number, s: number, l: number): Rgb {
  const sat = s / 100;
  const light = l / 100;
  const k = (n: number) => (n + h / 30) % 12;
  const a = sat * Math.min(light, 1 - light);
  const f = (n: number) =>
    light - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [f(0) * 255, f(8) * 255, f(4) * 255];
}

/** Parse #rgb, #rrggbb, rgb(...) and hsl(...) colors. Returns null otherwise. */
export function parseColor(value: string): Rgb | null {
  const color = value.trim().toLowerCase();

  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/.exec(color);
  if (hex) {
    const digits =
      hex[1].length === 3
        ? hex[1]
            .split("")
            .map((c) => c + c)
            .join("")
        : hex[1];
    return [0, 2, 4].map((i) => parseInt(digits.slice(i, i + 2), 16)) as Rgb;
  }

  const numbers = color.match(/-?\d*\.?\d+/g)?.map(Number);
  if (!numbers || numbers.length < 3) return null;
  if (color.startsWith("rgb")) {
    return [numbers[0], numbers[1], numbers[2]];
  }
  if (color.startsWith("hsl")) {
    return hslToRgb(numbers[0], numbers[1], numbers[2]);
  }
  return null;
}

function relativeLuminance([r, g, b]: Rgb): number {
  const channel = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

/** WCAG contrast ratio between two colors, or null if either is unparseable. */
export function contrastRatio(a: string, b: string): number | null {
  const ca = parseColor(a);
  const cb = parseColor(b);
  if (!ca || !cb) return null;
  const la = relativeLuminance(ca);
  const lb = relativeLuminance(cb);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

/**
 * True when `color` would be illegible (< 3:1) on the dark-theme icon tile.
 * Unparseable values (e.g. "currentColor") are treated as legible.
 */
export function isLowContrastOnDarkTile(color?: string): boolean {
  if (!color) return false;
  const ratio = contrastRatio(color, DARK_MUTED_BACKGROUND);
  return ratio !== null && ratio < MIN_ICON_CONTRAST;
}
