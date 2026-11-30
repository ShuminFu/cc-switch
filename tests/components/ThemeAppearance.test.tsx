import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useReducedMotionConfig } from "framer-motion";
import { afterEach, describe, expect, it } from "vitest";
import { ThemeProvider } from "@/components/theme-provider";
import { ThemeSettings } from "@/components/settings/ThemeSettings";
import { seriousAxeViolations } from "../utils/axe";

function MotionProbe() {
  const reduced = useReducedMotionConfig();
  return <span data-testid="motion">{String(reduced)}</span>;
}

const root = document.documentElement;

afterEach(() => {
  localStorage.removeItem("cc-switch-appearance");
  root.classList.remove("high-contrast");
  root.removeAttribute("style");
  delete root.dataset.reducedMotion;
});

const renderSettings = () =>
  render(
    <ThemeProvider>
      <ThemeSettings />
      <MotionProbe />
    </ThemeProvider>,
  );

describe("theming (CCS-732)", () => {
  it("applies an accent colour with a readable foreground and resets it", async () => {
    const user = userEvent.setup();
    renderSettings();
    expect(root.style.getPropertyValue("--primary")).toBe("");

    await user.click(screen.getByRole("button", { name: "#CA8A04" }));
    expect(root.style.getPropertyValue("--primary")).toMatch(/^\d/);
    expect(root.style.getPropertyValue("--ring")).toBe(
      root.style.getPropertyValue("--primary"),
    );
    // Yellow gets dark text.
    expect(root.style.getPropertyValue("--primary-foreground")).toBe("0 0% 0%");
    expect(
      JSON.parse(localStorage.getItem("cc-switch-appearance")!).accent,
    ).toBe("#CA8A04");

    await user.click(
      screen.getByRole("button", { name: "settings.accentReset" }),
    );
    expect(root.style.getPropertyValue("--primary")).toBe("");
  });

  it("toggles high contrast, which takes precedence over the accent", async () => {
    const user = userEvent.setup();
    renderSettings();
    await user.click(screen.getByRole("button", { name: "#DB2777" }));
    await user.click(
      screen.getByRole("switch", { name: "settings.highContrast" }),
    );
    expect(root.classList.contains("high-contrast")).toBe(true);
    expect(root.style.getPropertyValue("--primary")).toBe("");
    expect(await seriousAxeViolations()).toEqual([]);
  });

  it("scales the root font size", async () => {
    const user = userEvent.setup();
    renderSettings();
    await user.click(screen.getByRole("button", { name: "125%" }));
    expect(root.style.fontSize).toBe("125%");
    await user.click(screen.getByRole("button", { name: "100%" }));
    expect(root.style.fontSize).toBe("");
  });

  it("drives framer-motion and CSS from the reduced motion setting", async () => {
    const user = userEvent.setup();
    renderSettings();
    expect(root.dataset.reducedMotion).toBe("system");
    await user.click(
      screen.getByRole("button", {
        name: "settings.reducedMotionOptions.always",
      }),
    );
    expect(root.dataset.reducedMotion).toBe("always");
    expect(screen.getByTestId("motion")).toHaveTextContent("true");
    await user.click(
      screen.getByRole("button", {
        name: "settings.reducedMotionOptions.never",
      }),
    );
    expect(screen.getByTestId("motion")).toHaveTextContent("false");
  });

  it("restores stored preferences on start", () => {
    localStorage.setItem(
      "cc-switch-appearance",
      JSON.stringify({
        accent: "#16A34A",
        highContrast: false,
        fontScale: 1.125,
        reducedMotion: "always",
      }),
    );
    renderSettings();
    expect(root.style.fontSize).toBe("112.5%");
    expect(root.style.getPropertyValue("--primary")).not.toBe("");
    expect(root.dataset.reducedMotion).toBe("always");
  });
});
