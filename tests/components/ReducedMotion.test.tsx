/**
 * AX-01: with "reduce motion" (OS setting, emulated through a mocked
 * matchMedia, or the in-app override) view transitions and toasts do not
 * move.
 */
import { act, render, screen, waitFor } from "@testing-library/react";
import { useReducedMotionConfig } from "framer-motion";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import {
  DisplayPrefsProvider,
  REDUCE_MOTION_CLASS,
  useDisplayPrefs,
} from "@/components/DisplayPrefsProvider";
import { ViewTransition } from "@/components/app/ViewTransition";
import { ThemeProvider } from "@/components/theme-provider";
import { Toaster } from "@/components/ui/sonner";
import { toast } from "@/lib/toast";
import { MOTION_STORAGE_KEY } from "@/lib/displayPrefs";

const originalMatchMedia = window.matchMedia;

function mockReducedMotion(reduce: boolean) {
  window.matchMedia = ((query: string) => ({
    matches: query.includes("prefers-reduced-motion") ? reduce : false,
    media: query,
    onchange: null,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
    addListener: () => undefined,
    removeListener: () => undefined,
    dispatchEvent: () => false,
  })) as unknown as typeof window.matchMedia;
}

function MotionProbe() {
  const framerReduced = useReducedMotionConfig();
  const { reducedMotion, setMotion } = useDisplayPrefs();
  return (
    <div>
      <span data-testid="framer">{String(framerReduced)}</span>
      <span data-testid="effective">{String(reducedMotion)}</span>
      <button type="button" onClick={() => setMotion("full")}>
        full
      </button>
      <button type="button" onClick={() => setMotion("reduce")}>
        reduce
      </button>
    </div>
  );
}

function renderShell() {
  return render(
    <ThemeProvider>
      <DisplayPrefsProvider>
        <MotionProbe />
        <ViewTransition viewKey="providers">
          <p>view body</p>
        </ViewTransition>
        <Toaster />
      </DisplayPrefsProvider>
    </ThemeProvider>,
  );
}

describe("AX-01 reduce motion", () => {
  beforeEach(() => localStorage.removeItem(MOTION_STORAGE_KEY));
  afterEach(() => {
    window.matchMedia = originalMatchMedia;
    document.documentElement.classList.remove(REDUCE_MOTION_CLASS);
  });

  it("follows the OS setting: no view transition, no sliding toasts", async () => {
    mockReducedMotion(true);
    renderShell();

    expect(screen.getByTestId("effective").textContent).toBe("true");
    expect(screen.getByTestId("framer").textContent).toBe("true");
    expect(
      document.documentElement.classList.contains(REDUCE_MOTION_CLASS),
    ).toBe(true);
    // The view is rendered without an animated wrapper.
    const view = screen.getByText("view body").parentElement!;
    expect(view.dataset.viewTransition).toBe("none");
    expect(view.getAttribute("style") ?? "").not.toMatch(/opacity|transform/);

    act(() => {
      toast.success("saved");
    });
    const toastEl = await waitFor(() => {
      const el = document.querySelector("[data-sonner-toast]");
      expect(el).not.toBeNull();
      return el as HTMLElement;
    });
    expect(toastEl.className).toContain("!transition-none");
    expect(toastEl.className).toContain("!animate-none");
  });

  it("animates when nothing asks for reduced motion", () => {
    mockReducedMotion(false);
    renderShell();
    expect(screen.getByTestId("effective").textContent).toBe("false");
    expect(
      document.documentElement.classList.contains(REDUCE_MOTION_CLASS),
    ).toBe(false);
    const view = screen.getByText("view body").parentElement!;
    expect(view.dataset.viewTransition).toBe("fade");
  });

  it("the in-app override wins over the OS setting and is remembered", () => {
    mockReducedMotion(true);
    renderShell();
    act(() => screen.getByRole("button", { name: "full" }).click());
    expect(screen.getByTestId("effective").textContent).toBe("false");
    expect(screen.getByTestId("framer").textContent).toBe("false");
    expect(localStorage.getItem(MOTION_STORAGE_KEY)).toBe("full");

    mockReducedMotion(false);
    act(() => screen.getByRole("button", { name: "reduce" }).click());
    expect(screen.getByTestId("effective").textContent).toBe("true");
    expect(
      document.documentElement.classList.contains(REDUCE_MOTION_CLASS),
    ).toBe(true);
  });
});
