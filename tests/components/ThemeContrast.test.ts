import fs from "node:fs";
import path from "node:path";
import axe from "axe-core";
import { describe, expect, it } from "vitest";
import { accentTokens, hslTokenToRgb } from "@/lib/theme/accent";

/**
 * Theme contrast (CCS-732), computed with axe-core's colour module on the
 * CSS tokens, because jsdom cannot evaluate the color-contrast rule on the
 * rendered page (no layout, no stylesheet).
 */
const css = fs.readFileSync(
  path.resolve(__dirname, "../../src/index.css"),
  "utf8",
);

function tokens(selector: string): Record<string, string> {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const match = new RegExp(`(?:^|\\n)\\s*${escaped}\\s*\\{([^}]*)\\}`).exec(
    css,
  );
  if (!match) throw new Error(`no ${selector} block in index.css`);
  const out: Record<string, string> = {};
  for (const [, name, value] of match[1].matchAll(/--([\w-]+):\s*([^;]+);/g)) {
    out[name] = value.trim();
  }
  return out;
}

const light = tokens(":root");
const themes: Record<string, Record<string, string>> = {
  light,
  dark: { ...light, ...tokens(".dark") },
  "high-contrast": { ...light, ...tokens(".high-contrast") },
  "high-contrast dark": {
    ...light,
    ...tokens(".dark"),
    ...tokens(".dark.high-contrast"),
  },
};

// axe-core's colour utilities are not in its public typings.
type AxeColor = { red: number };
const axeColor = (
  axe.commons as unknown as {
    color: {
      Color: new (r: number, g: number, b: number, a: number) => AxeColor;
      getContrast: (bg: AxeColor, fg: AxeColor) => number;
      hasValidContrastRatio: (
        bg: AxeColor,
        fg: AxeColor,
        fontSize: number,
        isBold: boolean,
      ) => { isValid: boolean; contrastRatio: number };
    };
  }
).color;
const Color = axeColor.Color;
const toAxe = (token: string) => {
  const { r, g, b } = hslTokenToRgb(token);
  return new Color(r, g, b, 1);
};

/** [text, background] token pairs used for text in the UI. */
const TEXT_PAIRS: Array<[string, string]> = [
  ["foreground", "background"],
  ["card-foreground", "card"],
  ["popover-foreground", "popover"],
  ["primary-foreground", "primary"],
  ["secondary-foreground", "secondary"],
  ["muted-foreground", "background"],
  ["muted-foreground", "muted"],
  ["accent-foreground", "accent"],
  ["destructive-foreground", "destructive"],
];

const ratio = (theme: Record<string, string>, fg: string, bg: string) =>
  axeColor.getContrast(toAxe(theme[bg]), toAxe(theme[fg]));

describe("theme contrast with axe-core (CCS-732)", () => {
  it.each(["light", "dark"])(
    "%s theme text pairs meet WCAG AA (4.5:1)",
    (name) => {
      const theme = themes[name];
      for (const [fg, bg] of TEXT_PAIRS) {
        const result = axeColor.hasValidContrastRatio(
          toAxe(theme[bg]),
          toAxe(theme[fg]),
          14,
          false,
        );
        expect(
          result.isValid,
          `${name}: ${fg} on ${bg} = ${result.contrastRatio.toFixed(2)}`,
        ).toBe(true);
      }
    },
  );

  it.each(["high-contrast", "high-contrast dark"])(
    "%s theme text pairs meet WCAG AAA (7:1)",
    (name) => {
      const theme = themes[name];
      for (const [fg, bg] of TEXT_PAIRS) {
        const value = ratio(theme, fg, bg);
        expect(
          value,
          `${name}: ${fg} on ${bg} = ${value.toFixed(2)}`,
        ).toBeGreaterThanOrEqual(7);
      }
    },
  );

  it.each(Object.keys(themes))(
    "%s theme focus ring is visible against the background (3:1)",
    (name) => {
      const theme = themes[name];
      expect(ratio(theme, "ring", "background")).toBeGreaterThanOrEqual(3);
    },
  );

  it("picks a readable text colour for any accent", () => {
    const samples = [
      "#0073E6",
      "#FFFF00",
      "#777777",
      "#00A67E",
      "#FF6A00",
      "#111827",
      "#F472B6",
      "#22D3EE",
    ];
    for (const hex of samples) {
      const accent = accentTokens(hex)!;
      const value = axeColor.getContrast(
        toAxe(accent.primary),
        toAxe(accent.primaryForeground),
      );
      expect(value, `${hex} → ${value.toFixed(2)}`).toBeGreaterThanOrEqual(4.5);
    }
    expect(accentTokens("not-a-colour")).toBeNull();
  });
});
