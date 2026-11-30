import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "i18next";
import { useWindowControls } from "@/hooks/useWindowControls";

const toastErrorMock = vi.fn();
const windowMock = {
  isMaximized: vi.fn(),
  onResized: vi.fn(),
  setDecorations: vi.fn(),
  minimize: vi.fn(),
  toggleMaximize: vi.fn(),
  close: vi.fn(),
};
const unlistenMock = vi.fn();

vi.mock("sonner", () => ({
  toast: { error: (...args: unknown[]) => toastErrorMock(...args) },
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => windowMock,
}));

describe("useWindowControls", () => {
  beforeEach(() => {
    windowMock.isMaximized.mockResolvedValue(false);
    windowMock.onResized.mockResolvedValue(unlistenMock);
    windowMock.setDecorations.mockResolvedValue(undefined);
    windowMock.minimize.mockResolvedValue(undefined);
    windowMock.toggleMaximize.mockResolvedValue(undefined);
    windowMock.close.mockResolvedValue(undefined);
  });

  it("tracks the maximized state and cleans up the resize listener", async () => {
    windowMock.isMaximized.mockResolvedValue(true);
    const { result, unmount } = renderHook(() =>
      useWindowControls({ useAppWindowControls: false, settingsLoaded: false }),
    );
    await waitFor(() => expect(result.current.isMaximized).toBe(true));

    unmount();
    expect(unlistenMock).toHaveBeenCalled();
  });

  it("syncs decorations only once settings are loaded", async () => {
    const { rerender } = renderHook(
      ({ loaded }) =>
        useWindowControls({
          useAppWindowControls: true,
          settingsLoaded: loaded,
        }),
      { initialProps: { loaded: false } },
    );
    expect(windowMock.setDecorations).not.toHaveBeenCalled();

    rerender({ loaded: true });
    await waitFor(() =>
      expect(windowMock.setDecorations).toHaveBeenCalledWith(false),
    );
  });

  it("runs the window actions", async () => {
    const { result } = renderHook(() =>
      useWindowControls({ useAppWindowControls: true, settingsLoaded: true }),
    );

    await act(() => result.current.minimize());
    expect(windowMock.minimize).toHaveBeenCalled();

    windowMock.isMaximized.mockResolvedValue(true);
    await act(() => result.current.toggleMaximize());
    expect(windowMock.toggleMaximize).toHaveBeenCalled();
    expect(result.current.isMaximized).toBe(true);

    await act(() => result.current.close());
    expect(windowMock.close).toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("reports window action failures", async () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    windowMock.minimize.mockRejectedValue(new Error("denied"));
    windowMock.toggleMaximize.mockRejectedValue(new Error("denied"));
    windowMock.close.mockRejectedValue(new Error("denied"));
    windowMock.setDecorations.mockRejectedValue(new Error("denied"));
    windowMock.onResized.mockRejectedValue(new Error("denied"));

    const { result } = renderHook(() =>
      useWindowControls({ useAppWindowControls: true, settingsLoaded: true }),
    );
    await act(() => result.current.minimize());
    await act(() => result.current.toggleMaximize());
    await act(() => result.current.close());

    expect(toastErrorMock).toHaveBeenCalledTimes(3);
    expect(toastErrorMock).toHaveBeenCalledWith(
      i18n.t("notifications.windowControlFailed", { error: "denied" }),
    );
    await waitFor(() =>
      expect(consoleSpy).toHaveBeenCalledWith(
        "[App] Failed to update window decorations",
        expect.any(Error),
      ),
    );
    consoleSpy.mockRestore();
  });
});
