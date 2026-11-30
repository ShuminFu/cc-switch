import { describe, expect, it, beforeEach } from "vitest";
import { act, render } from "@testing-library/react";
import {
  HIGH_CONTRAST_MIN,
  contrastRatio,
  hexToHsl,
  parseHsl,
} from "@/lib/theme/contrast";
import {
  BASE_BACKGROUND,
  HIGH_CONTRAST_DARK,
  HIGH_CONTRAST_LIGHT,
  HIGH_CONTRAST_TEXT_PAIRS,
  themeVariables,
  type Palette,
} from "@/lib/theme/highContrast";
import { ThemeProvider, useTheme } from "@/components/theme-provider";

const ratio = (palette: Palette, text: string, bg: string) =>
  contrastRatio(parseHsl(palette[text]), parseHsl(palette[bg]));

// A spread of accents users might pick, including hard cases (yellow on
// white, dark blue on black, mid greys).
const ACCENTS = [
  "#4285f4",
  "#ffeb3b",
  "#00e5ff",
  "#ff9800",
  "#0d1b8c",
  "#808080",
  "#ff00ff",
  "#00a67e",
  "#000000",
  "#ffffff",
];

describe("UX-10: high-contrast theme reaches 7:1", () => {
  for (const [name, palette] of [
    ["light", HIGH_CONTRAST_LIGHT],
    ["dark", HIGH_CONTRAST_DARK],
  ] as const) {
    it.each(HIGH_CONTRAST_TEXT_PAIRS)(`${name}: %s on %s`, (text, bg) => {
      expect(ratio(palette, text, bg)).toBeGreaterThanOrEqual(
        HIGH_CONTRAST_MIN,
      );
    });
  }

  it.each(ACCENTS)("any accent (%s) is adjusted to 7:1", (accent) => {
    for (const dark of [false, true]) {
      const vars = themeVariables({
        dark,
        highContrast: true,
        accent,
        baseBackground: dark ? BASE_BACKGROUND.dark : BASE_BACKGROUND.light,
      });
      expect(
        ratio(vars, "primary-foreground", "primary"),
      ).toBeGreaterThanOrEqual(HIGH_CONTRAST_MIN);
      expect(ratio(vars, "primary", "background")).toBeGreaterThanOrEqual(
        HIGH_CONTRAST_MIN,
      );
      expect(ratio(vars, "ring", "background")).toBeGreaterThanOrEqual(
        HIGH_CONTRAST_MIN,
      );
    }
  });

  it("keeps the accent hue", () => {
    const vars = themeVariables({
      dark: false,
      highContrast: true,
      accent: "#ff9800",
      baseBackground: BASE_BACKGROUND.light,
    });
    expect(Math.round(parseHsl(vars.primary).h)).toBe(
      Math.round(hexToHsl("#ff9800").h),
    );
  });

  it("without high contrast an accent only gets a readable foreground", () => {
    const vars = themeVariables({
      dark: false,
      highContrast: false,
      accent: "#ffeb3b",
      baseBackground: BASE_BACKGROUND.light,
    });
    expect(Object.keys(vars).sort()).toEqual(
      ["primary", "primary-foreground", "ring"].sort(),
    );
    expect(vars["primary-foreground"]).toBe("0 0% 0%");
    expect(
      themeVariables({
        dark: false,
        highContrast: false,
        accent: null,
        baseBackground: BASE_BACKGROUND.light,
      }),
    ).toEqual({});
  });
});

describe("UX-10: ThemeProvider applies and stores the choice", () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute("style");
    document.documentElement.className = "";
  });

  function Controls() {
    const { setHighContrast, setAccent } = useTheme();
    return (
      <>
        <button onClick={() => setHighContrast(true)}>hc-on</button>
        <button onClick={() => setHighContrast(false)}>hc-off</button>
        <button onClick={() => setAccent("#00a67e")}>accent</button>
        <button onClick={() => setAccent(null)}>reset</button>
      </>
    );
  }

  it("writes the palette into CSS variables and removes it again", () => {
    const { getByText } = render(
      <ThemeProvider defaultTheme="light">
        <Controls />
      </ThemeProvider>,
    );
    const root = document.documentElement;
    act(() => getByText("hc-on").click());
    expect(root.classList.contains("high-contrast")).toBe(true);
    expect(root.style.getPropertyValue("--foreground")).toBe("0 0% 0%");
    expect(window.localStorage.getItem("cc-switch-high-contrast")).toBe("1");

    act(() => getByText("accent").click());
    expect(window.localStorage.getItem("cc-switch-accent")).toBe("#00a67e");
    const primary = parseHsl(root.style.getPropertyValue("--primary"));
    expect(
      contrastRatio(primary, parseHsl("0 0% 100%")),
    ).toBeGreaterThanOrEqual(HIGH_CONTRAST_MIN);

    act(() => getByText("hc-off").click());
    expect(root.classList.contains("high-contrast")).toBe(false);
    expect(root.style.getPropertyValue("--foreground")).toBe("");
    // The accent stays, without the 7:1 adjustment.
    expect(root.style.getPropertyValue("--primary")).not.toBe("");

    act(() => getByText("reset").click());
    expect(root.style.getPropertyValue("--primary")).toBe("");
    expect(window.localStorage.getItem("cc-switch-accent")).toBeNull();
  });

  it("restores the stored choice on start", () => {
    window.localStorage.setItem("cc-switch-high-contrast", "1");
    render(
      <ThemeProvider defaultTheme="dark">
        <span />
      </ThemeProvider>,
    );
    expect(
      document.documentElement.style.getPropertyValue("--background"),
    ).toBe("0 0% 0%");
  });
});
