import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ThemeProvider, useTheme } from "@/components/theme-provider";

const setWindowThemeMock = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/settings", () => ({
  settingsApi: { setWindowTheme: setWindowThemeMock },
}));

type Listener = () => void;

function mockMatchMedia(initialDark: boolean) {
  const listeners = new Set<Listener>();
  const mql = {
    matches: initialDark,
    media: "(prefers-color-scheme: dark)",
    addEventListener: (_: string, l: Listener) => listeners.add(l),
    removeEventListener: (_: string, l: Listener) => listeners.delete(l),
  };
  window.matchMedia = vi.fn(() => mql) as unknown as typeof window.matchMedia;
  return {
    setDark(dark: boolean) {
      mql.matches = dark;
      listeners.forEach((l) => l());
    },
    listenerCount: () => listeners.size,
  };
}

function ThemeProbe() {
  const { theme, setTheme } = useTheme();
  return (
    <div>
      <span data-testid="theme">{theme}</span>
      <button onClick={() => setTheme("dark")}>dark</button>
      <button onClick={() => setTheme("light")}>light</button>
      <button onClick={() => setTheme("system")}>system</button>
    </div>
  );
}

const rootClasses = () => Array.from(document.documentElement.classList);

describe("ThemeProvider", () => {
  const originalMatchMedia = window.matchMedia;

  beforeEach(() => {
    localStorage.clear();
    document.documentElement.className = "";
    setWindowThemeMock.mockReset();
    setWindowThemeMock.mockResolvedValue(undefined);
  });

  afterEach(() => {
    window.matchMedia = originalMatchMedia;
  });

  it("follows the OS scheme for the system theme and reacts to changes", () => {
    const media = mockMatchMedia(true);
    render(
      <ThemeProvider>
        <ThemeProbe />
      </ThemeProvider>,
    );

    expect(screen.getByTestId("theme")).toHaveTextContent("system");
    expect(rootClasses()).toEqual(["dark"]);
    expect(setWindowThemeMock).toHaveBeenCalledWith("system");

    act(() => media.setDark(false));
    expect(rootClasses()).toContain("light");
    expect(rootClasses()).not.toContain("dark");
  });

  it("restores a stored theme and persists changes", () => {
    mockMatchMedia(false);
    localStorage.setItem("cc-switch-theme", "dark");
    render(
      <ThemeProvider>
        <ThemeProbe />
      </ThemeProvider>,
    );

    expect(screen.getByTestId("theme")).toHaveTextContent("dark");
    expect(rootClasses()).toEqual(["dark"]);

    act(() => screen.getByText("light").click());
    expect(screen.getByTestId("theme")).toHaveTextContent("light");
    expect(rootClasses()).toEqual(["light"]);
    expect(localStorage.getItem("cc-switch-theme")).toBe("light");
    expect(setWindowThemeMock).toHaveBeenLastCalledWith("light");
  });

  it("ignores OS changes while an explicit theme is selected", () => {
    const media = mockMatchMedia(false);
    render(
      <ThemeProvider defaultTheme="light" storageKey="custom-theme-key">
        <ThemeProbe />
      </ThemeProvider>,
    );

    expect(rootClasses()).toEqual(["light"]);
    act(() => media.setDark(true));
    expect(rootClasses()).toEqual(["light"]);
    expect(localStorage.getItem("custom-theme-key")).toBe("light");
  });

  it("falls back to the default for an invalid stored value", () => {
    mockMatchMedia(false);
    localStorage.setItem("cc-switch-theme", "neon");
    render(
      <ThemeProvider defaultTheme="dark">
        <ThemeProbe />
      </ThemeProvider>,
    );
    expect(screen.getByTestId("theme")).toHaveTextContent("dark");
  });

  it("swallows native window theme errors", async () => {
    mockMatchMedia(false);
    setWindowThemeMock.mockRejectedValue(new Error("not in tauri"));
    const debug = vi.spyOn(console, "debug").mockImplementation(() => {});
    render(
      <ThemeProvider defaultTheme="dark">
        <ThemeProbe />
      </ThemeProvider>,
    );
    await act(async () => {});
    expect(debug).toHaveBeenCalled();
    debug.mockRestore();
  });

  it("throws when useTheme is used outside the provider", () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(() => render(<ThemeProbe />)).toThrow(
      "useTheme must be used within a ThemeProvider",
    );
    error.mockRestore();
  });
});
