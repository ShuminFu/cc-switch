/** AX-02: interface zoom (90–150 %, Ctrl/Cmd +/−/0, persisted per device). */
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import {
  ZOOM_STORAGE_KEY,
  clampZoom,
  readZoom,
  stepZoom,
  zoomKeyAction,
} from "@/lib/displayPrefs";
import { DisplayPrefsProvider } from "@/components/DisplayPrefsProvider";
import { DisplaySettings } from "@/components/settings/DisplaySettings";

const key = (k: string, mods: Partial<KeyboardEventInit> = {}) => ({
  key: k,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  ...mods,
});

describe("AX-02 zoom helpers", () => {
  it("clamps to 90–150 % in 10 % steps", () => {
    expect(clampZoom(0.5)).toBe(0.9);
    expect(clampZoom(2)).toBe(1.5);
    expect(clampZoom(1.149)).toBe(1.1);
    expect(clampZoom(Number.NaN)).toBe(1);
    expect(stepZoom(1, 1)).toBe(1.1);
    expect(stepZoom(1.5, 1)).toBe(1.5);
    expect(stepZoom(0.9, -1)).toBe(0.9);
    // Floating point steps stay on the grid.
    let z = 0.9;
    for (let i = 0; i < 6; i++) z = stepZoom(z, 1);
    expect(z).toBe(1.5);
  });

  it("maps Ctrl/Cmd +, −, 0 to zoom actions only", () => {
    expect(zoomKeyAction(key("=", { ctrlKey: true }))).toBe("in");
    expect(zoomKeyAction(key("+", { metaKey: true }))).toBe("in");
    expect(zoomKeyAction(key("-", { ctrlKey: true }))).toBe("out");
    expect(zoomKeyAction(key("0", { metaKey: true }))).toBe("reset");
    expect(zoomKeyAction(key("="))).toBeNull();
    expect(zoomKeyAction(key("0", { ctrlKey: true, altKey: true }))).toBeNull();
    expect(zoomKeyAction(key("k", { ctrlKey: true }))).toBeNull();
  });

  it("reads junk from storage as 100 %", () => {
    localStorage.setItem(ZOOM_STORAGE_KEY, "banana");
    expect(readZoom()).toBe(1);
    localStorage.setItem(ZOOM_STORAGE_KEY, "1.3");
    expect(readZoom()).toBe(1.3);
    localStorage.removeItem(ZOOM_STORAGE_KEY);
  });
});

describe("AX-02 zoom in the app", () => {
  afterEach(() => {
    localStorage.removeItem(ZOOM_STORAGE_KEY);
    document.documentElement.style.removeProperty("zoom");
  });

  it("keyboard shortcuts change, persist and reset the zoom", () => {
    render(
      <DisplayPrefsProvider>
        <DisplaySettings />
      </DisplayPrefsProvider>,
    );
    const value = screen.getByTestId("ui-zoom-value");
    expect(value.textContent).toBe("100%");

    act(() => {
      fireEvent.keyDown(window, { key: "=", ctrlKey: true });
      fireEvent.keyDown(window, { key: "=", ctrlKey: true });
    });
    expect(value.textContent).toBe("120%");
    expect(localStorage.getItem(ZOOM_STORAGE_KEY)).toBe("1.2");
    // Outside Tauri the scale is CSS zoom on the root element.
    expect(document.documentElement.dataset.uiZoom).toBe("1.2");

    for (let i = 0; i < 10; i++) {
      act(() => {
        fireEvent.keyDown(window, { key: "-", metaKey: true });
      });
    }
    expect(value.textContent).toBe("90%");

    act(() => {
      fireEvent.keyDown(window, { key: "0", ctrlKey: true });
    });
    expect(value.textContent).toBe("100%");
    expect(localStorage.getItem(ZOOM_STORAGE_KEY)).toBeNull();
  });

  it("the settings slider and buttons set the zoom", () => {
    localStorage.setItem(ZOOM_STORAGE_KEY, "1.5");
    render(
      <DisplayPrefsProvider>
        <DisplaySettings />
      </DisplayPrefsProvider>,
    );
    expect(screen.getByTestId("ui-zoom-value").textContent).toBe("150%");
    expect(
      screen.getByRole("button", { name: "settings.display.zoomIn" }),
    ).toBeDisabled();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.display.zoomOut" }),
    );
    expect(screen.getByTestId("ui-zoom-value").textContent).toBe("140%");
    fireEvent.change(
      screen.getByRole("slider", { name: "settings.display.zoom" }),
      { target: { value: "110" } },
    );
    expect(screen.getByTestId("ui-zoom-value").textContent).toBe("110%");
  });
});
