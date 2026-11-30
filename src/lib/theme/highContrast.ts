/**
 * UX-10: high-contrast palettes. Values use the app's CSS-variable format
 * (`--background: <h> <s>% <l>%`). Every text/background pair listed in
 * `HIGH_CONTRAST_TEXT_PAIRS` reaches WCAG AAA (7:1); see
 * tests/lib/highContrast.test.ts.
 */
import {
  HIGH_CONTRAST_MIN,
  accentFor,
  formatHsl,
  hexToHsl,
  parseHsl,
} from "./contrast";

/** Backgrounds of the normal light/dark themes (src/index.css). */
export const BASE_BACKGROUND = { light: "0 0% 100%", dark: "240 5% 12%" };

export type Palette = Record<string, string>;

export const HIGH_CONTRAST_LIGHT: Palette = {
  background: "0 0% 100%",
  foreground: "0 0% 0%",
  card: "0 0% 100%",
  "card-foreground": "0 0% 0%",
  popover: "0 0% 100%",
  "popover-foreground": "0 0% 0%",
  primary: "220 100% 25%",
  "primary-foreground": "0 0% 100%",
  secondary: "0 0% 92%",
  "secondary-foreground": "0 0% 0%",
  muted: "0 0% 92%",
  "muted-foreground": "0 0% 20%",
  accent: "0 0% 88%",
  "accent-foreground": "0 0% 0%",
  destructive: "0 100% 27%",
  "destructive-foreground": "0 0% 100%",
  border: "0 0% 0%",
  input: "0 0% 0%",
  ring: "220 100% 25%",
};

export const HIGH_CONTRAST_DARK: Palette = {
  background: "0 0% 0%",
  foreground: "0 0% 100%",
  card: "0 0% 4%",
  "card-foreground": "0 0% 100%",
  popover: "0 0% 4%",
  "popover-foreground": "0 0% 100%",
  primary: "210 100% 75%",
  "primary-foreground": "0 0% 0%",
  secondary: "0 0% 15%",
  "secondary-foreground": "0 0% 100%",
  muted: "0 0% 15%",
  "muted-foreground": "0 0% 80%",
  accent: "0 0% 20%",
  "accent-foreground": "0 0% 100%",
  destructive: "0 100% 75%",
  "destructive-foreground": "0 0% 0%",
  border: "0 0% 100%",
  input: "0 0% 100%",
  ring: "210 100% 75%",
};

/** [text, background] token pairs that carry text in the UI. */
export const HIGH_CONTRAST_TEXT_PAIRS: Array<[string, string]> = [
  ["foreground", "background"],
  ["card-foreground", "card"],
  ["popover-foreground", "popover"],
  ["primary-foreground", "primary"],
  ["primary", "background"],
  ["secondary-foreground", "secondary"],
  ["muted-foreground", "muted"],
  ["muted-foreground", "background"],
  ["accent-foreground", "accent"],
  ["destructive-foreground", "destructive"],
  ["destructive", "background"],
  ["foreground", "card"],
];

/** Tokens the provider writes inline (and removes again). */
export const THEME_TOKENS = Object.keys(HIGH_CONTRAST_LIGHT);

/**
 * CSS variables to set for the current choice: the high-contrast palette
 * (if on) plus the accent (if any), adjusted to 7:1 in high contrast.
 * Empty when nothing overrides the stylesheet.
 */
export function themeVariables(options: {
  dark: boolean;
  highContrast: boolean;
  accent: string | null;
  /** Background of the normal (non high-contrast) theme. */
  baseBackground: string;
}): Palette {
  const vars: Palette = options.highContrast
    ? { ...(options.dark ? HIGH_CONTRAST_DARK : HIGH_CONTRAST_LIGHT) }
    : {};
  if (options.accent) {
    let accent;
    try {
      accent = hexToHsl(options.accent);
    } catch {
      return vars;
    }
    const background = parseHsl(vars.background ?? options.baseBackground);
    const { primary, primaryForeground } = accentFor(
      accent,
      background,
      options.highContrast ? HIGH_CONTRAST_MIN : undefined,
    );
    vars.primary = formatHsl(primary);
    vars["primary-foreground"] = formatHsl(primaryForeground);
    vars.ring = formatHsl(primary);
  }
  return vars;
}
