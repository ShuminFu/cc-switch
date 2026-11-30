import { act, fireEvent, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useAppShortcuts } from "@/hooks/useAppShortcuts";
import { usePanelActionRunner } from "@/components/app/usePanelActionRunner";
import type { AppPanelRefs } from "@/components/app/types";

describe("useAppShortcuts palette handlers (CCS-725)", () => {
  it("opens the palette with Ctrl/Cmd+K, even from a text field", () => {
    const onOpenPalette = vi.fn();
    renderHook(() => useAppShortcuts("providers", vi.fn(), { onOpenPalette }));
    fireEvent.keyDown(window, { key: "k", metaKey: true });
    const input = document.createElement("input");
    document.body.appendChild(input);
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    input.remove();
    expect(onOpenPalette).toHaveBeenCalledTimes(2);
  });

  it("opens global search with Ctrl+Shift+F", () => {
    const onOpenSearch = vi.fn();
    renderHook(() => useAppShortcuts("providers", vi.fn(), { onOpenSearch }));
    fireEvent.keyDown(window, { key: "F", ctrlKey: true, shiftKey: true });
    expect(onOpenSearch).toHaveBeenCalled();
  });

  it("opens the cheat sheet with ? but not while typing", () => {
    const onOpenCheatSheet = vi.fn();
    renderHook(() =>
      useAppShortcuts("providers", vi.fn(), { onOpenCheatSheet }),
    );
    const input = document.createElement("input");
    document.body.appendChild(input);
    fireEvent.keyDown(input, { key: "?", shiftKey: true });
    expect(onOpenCheatSheet).not.toHaveBeenCalled();
    input.remove();
    fireEvent.keyDown(window, { key: "?", shiftKey: true });
    expect(onOpenCheatSheet).toHaveBeenCalledTimes(1);
  });
});

describe("usePanelActionRunner (CCS-725)", () => {
  it("navigates and runs the action once the panel handle exists", () => {
    vi.useFakeTimers();
    try {
      const refs = {
        promptPanelRef: { current: null },
        mcpPanelRef: { current: null },
        skillsPageRef: { current: null },
        unifiedSkillsPanelRef: { current: null },
      } as unknown as AppPanelRefs;
      const setView = vi.fn();
      const action = vi.fn();
      const { result } = renderHook(() => usePanelActionRunner(refs, setView));
      act(() => result.current("mcp", action));
      expect(setView).toHaveBeenCalledWith("mcp");
      expect(action).not.toHaveBeenCalled();
      (refs.mcpPanelRef as { current: unknown }).current = {
        openAdd: vi.fn(),
      };
      act(() => {
        vi.advanceTimersByTime(100);
      });
      expect(action).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });
});
