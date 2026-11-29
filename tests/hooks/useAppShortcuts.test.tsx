import { fireEvent, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useAppShortcuts } from "@/hooks/useAppShortcuts";

describe("useAppShortcuts (CCS-213)", () => {
  it("opens settings with Ctrl+,", () => {
    const setView = vi.fn();
    renderHook(() => useAppShortcuts("providers", setView));
    fireEvent.keyDown(window, { key: ",", ctrlKey: true });
    expect(setView).toHaveBeenCalledWith("settings");
  });

  it("Escape goes back to providers, or from discovery to skills", () => {
    const setView = vi.fn();
    const { rerender } = renderHook(
      ({ view }) => useAppShortcuts(view, setView),
      { initialProps: { view: "settings" } },
    );
    fireEvent.keyDown(window, { key: "Escape" });
    expect(setView).toHaveBeenLastCalledWith("providers");

    rerender({ view: "skillsDiscovery" });
    fireEvent.keyDown(window, { key: "Escape" });
    expect(setView).toHaveBeenLastCalledWith("skills");
  });

  it("leaves Escape to an open dialog", () => {
    const setView = vi.fn();
    renderHook(() => useAppShortcuts("settings", setView));
    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    document.body.appendChild(dialog);
    try {
      fireEvent.keyDown(window, { key: "Escape" });
      expect(setView).not.toHaveBeenCalled();
    } finally {
      dialog.remove();
    }
  });
});
