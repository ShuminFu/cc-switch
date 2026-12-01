import { fireEvent, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useAppShortcuts } from "@/hooks/useAppShortcuts";

vi.mock("@/lib/platform", () => ({
  isModKey: (e: KeyboardEvent) => e.ctrlKey || e.metaKey,
}));

function setup() {
  const handlers = {
    openSettings: vi.fn(),
    openShortcutsHelp: vi.fn(),
    toggleCommandPalette: vi.fn(),
    goBack: vi.fn(),
  };
  renderHook(() => useAppShortcuts({ currentView: "providers", ...handlers }));
  return handlers;
}

describe("useAppShortcuts", () => {
  it("Ctrl/Cmd+K toggles the command palette, even inside a text field (UX-F2)", () => {
    const handlers = setup();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(handlers.toggleCommandPalette).toHaveBeenCalledTimes(1);

    const input = document.createElement("input");
    document.body.appendChild(input);
    fireEvent.keyDown(input, { key: "K", metaKey: true });
    expect(handlers.toggleCommandPalette).toHaveBeenCalledTimes(2);
    input.remove();

    // 带 Shift / Alt 或不带修饰键都不触发
    fireEvent.keyDown(window, { key: "k" });
    fireEvent.keyDown(window, { key: "k", ctrlKey: true, shiftKey: true });
    expect(handlers.toggleCommandPalette).toHaveBeenCalledTimes(2);
  });

  it("keeps the existing settings and help shortcuts", () => {
    const handlers = setup();
    fireEvent.keyDown(window, { key: ",", ctrlKey: true });
    fireEvent.keyDown(window, { key: "?" });
    expect(handlers.openSettings).toHaveBeenCalledTimes(1);
    expect(handlers.openShortcutsHelp).toHaveBeenCalledTimes(1);
  });
});
