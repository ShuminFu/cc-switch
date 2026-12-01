import { render, screen, waitFor } from "@testing-library/react";
import { domAnimation, m } from "framer-motion";
import { afterEach, describe, expect, it } from "vitest";
import { ThemeProvider } from "@/components/theme-provider";
import motionFeatures from "@/lib/theme/motionFeatures";

/**
 * CCS-1102: ThemeProvider's LazyMotion loads the domAnimation features in
 * their own chunk; `m.*` components start animating once they arrive.
 */
afterEach(() => {
  localStorage.removeItem("cc-switch-appearance");
  delete document.documentElement.dataset.reducedMotion;
});

describe("lazily loaded motion features", () => {
  it("is the fade/slide feature set, without projection or drag", () => {
    expect(motionFeatures).toBe(domAnimation);
    expect(motionFeatures).not.toHaveProperty("drag");
    expect(motionFeatures).not.toHaveProperty("layout");
  });

  it("animates m.* components once the features load", async () => {
    // Reduced motion jumps straight to the target values.
    localStorage.setItem(
      "cc-switch-appearance",
      JSON.stringify({ reducedMotion: "always" }),
    );
    render(
      <ThemeProvider>
        <m.div
          data-testid="fade"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
        />
      </ThemeProvider>,
    );
    expect(screen.getByTestId("fade").style.opacity).toBe("0");
    await waitFor(() =>
      expect(screen.getByTestId("fade").style.opacity).toBe("1"),
    );
  });
});
