import { renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const { windowMock } = vi.hoisted(() => ({
  windowMock: {
    isMaximized: vi.fn(),
    onResized: vi.fn(),
    setDecorations: vi.fn(),
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    close: vi.fn(),
  },
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => windowMock,
}));

vi.mock("sonner", () => ({ toast: { error: vi.fn() } }));

import { useWindowControls } from "@/hooks/useWindowControls";

describe("useWindowControls", () => {
  it("removes a resize listener that resolves after unmount", async () => {
    const unlisten = vi.fn();
    let resolveOnResized: (off: () => void) => void = () => {};
    windowMock.isMaximized.mockResolvedValue(false);
    windowMock.onResized.mockReturnValue(
      new Promise<() => void>((resolve) => {
        resolveOnResized = resolve;
      }),
    );

    const { unmount } = renderHook(() => useWindowControls(false, false));
    await waitFor(() => expect(windowMock.onResized).toHaveBeenCalled());
    unmount();

    resolveOnResized(unlisten);
    await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1));
  });

  it("syncs decorations only once settings are ready", async () => {
    windowMock.isMaximized.mockResolvedValue(true);
    windowMock.onResized.mockResolvedValue(vi.fn());
    windowMock.setDecorations.mockReset().mockResolvedValue(undefined);

    const { result, rerender } = renderHook(
      ({ ready }) => useWindowControls(true, ready),
      { initialProps: { ready: false } },
    );
    await waitFor(() => expect(result.current.isWindowMaximized).toBe(true));
    expect(windowMock.setDecorations).not.toHaveBeenCalled();

    rerender({ ready: true });
    await waitFor(() =>
      expect(windowMock.setDecorations).toHaveBeenCalledWith(false),
    );
  });
});
