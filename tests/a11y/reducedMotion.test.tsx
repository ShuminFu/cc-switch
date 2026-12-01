// A11Y-05: motion follows the OS "reduce motion" setting; muted text keeps
// WCAG AA contrast in both themes.
import fs from "node:fs";
import path from "node:path";
import { renderHook } from "@testing-library/react";
import postcss from "postcss";
import { useReducedMotionConfig } from "framer-motion";
import type { ReactNode } from "react";
import { beforeAll, describe, expect, it } from "vitest";
import { AppMotionConfig } from "@/components/app/AppMotionConfig";

beforeAll(() => {
  // The OS asks for reduced motion.
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    writable: true,
    value: (query: string) => ({
      matches: query.includes("prefers-reduced-motion"),
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }),
  });
});

describe("reduced motion (A11Y-05)", () => {
  it("framer-motion animations honour the OS setting inside the app", () => {
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AppMotionConfig>{children}</AppMotionConfig>
    );
    const { result } = renderHook(() => useReducedMotionConfig(), { wrapper });
    expect(result.current).toBe(true);
  });

  it("the app root is wrapped in AppMotionConfig", () => {
    const main = fs.readFileSync(path.resolve("src/main.tsx"), "utf8");
    expect(main).toMatch(/<AppMotionConfig>\s*<App \/>/);
  });

  it("CSS animations and transitions stop under prefers-reduced-motion", () => {
    const css = fs.readFileSync(path.resolve("src/index.css"), "utf8");
    const block = css.slice(css.indexOf("@media (prefers-reduced-motion"));
    expect(block).toMatch(/animation-duration:\s*0\.01ms !important/);
    expect(block).toMatch(/animation-iteration-count:\s*1 !important/);
    expect(block).toMatch(/transition-duration:\s*0\.01ms !important/);
  });
});

/**
 * The value of `property` for `el` from the rules inside the
 * prefers-reduced-motion block of index.css (that block decides the
 * outcome: every declaration there is !important). Cascade: highest
 * specificity wins, later rule on a tie.
 */
function reducedMotionValue(el: Element, property: string): string | null {
  const css = fs.readFileSync(path.resolve("src/index.css"), "utf8");
  const root = postcss.parse(css);
  let best: { spec: number[]; order: number; value: string } | null = null;
  let order = 0;
  root.walkAtRules("media", (media) => {
    if (!media.params.includes("prefers-reduced-motion: reduce")) return;
    media.walkRules((rule) => {
      for (const selector of rule.selectors) {
        order++;
        if (!el.matches(selector.replace(/::(before|after)$/, ""))) continue;
        if (/::(before|after)$/.test(selector)) continue;
        const spec = specificity(selector);
        rule.walkDecls(property, (decl) => {
          const wins =
            !best ||
            compareSpec(spec, best.spec) > 0 ||
            (compareSpec(spec, best.spec) === 0 && order >= best.order);
          if (wins) best = { spec, order, value: decl.value };
        });
      }
    });
  });
  return (best as { value: string } | null)?.value ?? null;
}

function specificity(selector: string): number[] {
  const ids = (selector.match(/#[\w-]+/g) ?? []).length;
  const classes = (selector.match(/\.[\w-]+|\[[^\]]+\]|:(?!:)[\w-]+/g) ?? [])
    .length;
  const types = (
    selector.replace(/[.#:[][^\s>+~]*/g, "").match(/[a-z]+/gi) ?? []
  ).length;
  return [ids, classes, types];
}

function compareSpec(a: number[], b: number[]): number {
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] - b[i];
  return 0;
}

describe("spinners keep turning under reduced motion", () => {
  it("animate-spin keeps an infinite, slow rotation (busy cue)", () => {
    const spinner = document.createElement("svg");
    spinner.setAttribute("class", "h-4 w-4 animate-spin");
    expect(reducedMotionValue(spinner, "animation-iteration-count")).toBe(
      "infinite",
    );
    const duration = reducedMotionValue(spinner, "animation-duration");
    expect(duration).toMatch(/^\d+(\.\d+)?s$/);
    expect(parseFloat(duration!)).toBeGreaterThanOrEqual(1);
  });

  it("other animations (pulse skeletons, transitions) still stop", () => {
    const pulse = document.createElement("div");
    pulse.setAttribute("class", "animate-pulse");
    expect(reducedMotionValue(pulse, "animation-iteration-count")).toBe("1");
    expect(reducedMotionValue(pulse, "animation-duration")).toBe("0.01ms");
    const plain = document.createElement("div");
    expect(reducedMotionValue(plain, "transition-duration")).toBe("0.01ms");
  });
});

function hslToRgb(h: number, s: number, l: number): number[] {
  s /= 100;
  l /= 100;
  const k = (n: number) => (n + h / 30) % 12;
  const a = s * Math.min(l, 1 - l);
  const f = (n: number) =>
    l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [f(0), f(8), f(4)];
}

function luminance([r, g, b]: number[]): number {
  const c = (v: number) =>
    v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  return 0.2126 * c(r) + 0.7152 * c(g) + 0.0722 * c(b);
}

function contrast(a: number[], b: number[]): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

function tokens(block: string): Record<string, number[]> {
  const out: Record<string, number[]> = {};
  for (const m of block.matchAll(
    /--([\w-]+):\s*([\d.]+)\s+([\d.]+)%\s+([\d.]+)%;/g,
  )) {
    out[m[1]] = [Number(m[2]), Number(m[3]), Number(m[4])];
  }
  return out;
}

describe("muted text contrast (A11Y-05)", () => {
  const css = fs.readFileSync(path.resolve("src/index.css"), "utf8");
  const light = tokens(css.slice(css.indexOf(":root"), css.indexOf(".dark")));
  const darkStart = css.indexOf(".dark");
  const dark = tokens(css.slice(darkStart, css.indexOf("}", darkStart)));

  it.each([
    ["light", light],
    ["dark", dark],
  ])(
    "%s theme: muted-foreground reaches 4.5:1 on background, card and muted",
    (_name, theme) => {
      const fg = hslToRgb(
        ...(theme["muted-foreground"] as [number, number, number]),
      );
      for (const bg of ["background", "card", "muted"]) {
        const ratio = contrast(
          fg,
          hslToRgb(...(theme[bg] as [number, number, number])),
        );
        expect(ratio, bg).toBeGreaterThanOrEqual(4.5);
      }
    },
  );
});
