import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ProviderIcon } from "@/components/ProviderIcon";
import {
  DARK_MUTED_BACKGROUND,
  contrastRatio,
  isLowContrastOnDarkTile,
} from "@/lib/iconContrast";

const DARK_FALLBACK_CLASS = "dark:!text-foreground";

describe("iconContrast", () => {
  it("computes WCAG contrast against the dark icon tile", () => {
    expect(contrastRatio("#000000", DARK_MUTED_BACKGROUND)).toBeLessThan(2);
    expect(contrastRatio("#ffffff", DARK_MUTED_BACKGROUND)).toBeGreaterThan(10);
    expect(contrastRatio("#fff", "rgb(255, 255, 255)")).toBeCloseTo(1);
  });

  it("flags black / near-black but not brand colors or currentColor", () => {
    expect(isLowContrastOnDarkTile("#000000")).toBe(true);
    expect(isLowContrastOnDarkTile("#181717")).toBe(true);
    expect(isLowContrastOnDarkTile("#D4915D")).toBe(false);
    expect(isLowContrastOnDarkTile("currentColor")).toBe(false);
    expect(isLowContrastOnDarkTile(undefined)).toBe(false);
  });
});

describe("ProviderIcon dark-mode legibility", () => {
  it("falls back to the foreground in dark mode for a saved #000000 color", () => {
    const { container } = render(
      <ProviderIcon icon="github" name="GitHub Copilot" color="#000000" />,
    );
    const span = container.querySelector("span[title='GitHub Copilot']");
    expect(span).not.toBeNull();
    expect(span!.className).toContain(DARK_FALLBACK_CLASS);
    // Light theme still uses the stored color.
    expect((span as HTMLElement).style.color).toBe("rgb(0, 0, 0)");
  });

  it("keeps legible brand colors untouched", () => {
    const { container } = render(
      <ProviderIcon icon="anthropic" name="Anthropic" color="#D4915D" />,
    );
    const span = container.querySelector("span[title='Anthropic']");
    expect(span!.className).not.toContain(DARK_FALLBACK_CLASS);
  });

  it("uses the foreground for monochrome icons without a stored color", () => {
    for (const icon of ["amux", "github", "xiaomimimo", "crazyrouter"]) {
      const { container } = render(<ProviderIcon icon={icon} name={icon} />);
      const span = container.querySelector(
        `span[title='${icon}']`,
      ) as HTMLElement;
      expect(span.style.color).toBe("");
      expect(span.className).not.toContain(DARK_FALLBACK_CLASS);
    }
  });
});
