import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useWindowChrome } from "@/hooks/useWindowChrome";

const { windowMock, resized, toastErrorMock } = vi.hoisted(() => {
  const resized: {
    resolve: (unlisten: () => void) => void;
    callback: (() => void) | undefined;
  } = { resolve: () => {}, callback: undefined };
  return {
    resized,
    toastErrorMock: vi.fn(),
    windowMock: {
      isMaximized: vi.fn(),
      onResized: vi.fn(),
      minimize: vi.fn(),
      toggleMaximize: vi.fn(),
      close: vi.fn(),
      setDecorations: vi.fn(),
    },
  };
});

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => windowMock,
}));

vi.mock("sonner", () => ({
  toast: { error: (...args: unknown[]) => toastErrorMock(...args) },
}));

const flushPromises = () =>
  act(async () => {
    await Promise.resolve();
  });

describe("useWindowChrome", () => {
  beforeEach(() => {
    resized.callback = undefined;
    windowMock.isMaximized.mockResolvedValue(false);
    windowMock.onResized.mockImplementation((callback: () => void) => {
      resized.callback = callback;
      return new Promise<() => void>((resolve) => {
        resized.resolve = resolve;
      });
    });
    windowMock.minimize.mockResolvedValue(undefined);
    windowMock.toggleMaximize.mockResolvedValue(undefined);
    windowMock.close.mockResolvedValue(undefined);
    windowMock.setDecorations.mockResolvedValue(undefined);
  });

  const renderChrome = (
    options = { useAppWindowControls: false, settingsLoaded: false },
  ) => renderHook((props) => useWindowChrome(props), { initialProps: options });

  it("removes the resize listener that resolves after unmount", async () => {
    const { unmount } = renderChrome();
    await waitFor(() => expect(windowMock.onResized).toHaveBeenCalledTimes(1));

    unmount();
    const unlisten = vi.fn();
    await act(async () => {
      resized.resolve(unlisten);
    });

    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("tracks the maximized state on resize and unlistens on unmount", async () => {
    const { result, unmount } = renderChrome();
    await waitFor(() => expect(windowMock.onResized).toHaveBeenCalledTimes(1));
    const unlisten = vi.fn();
    await act(async () => {
      resized.resolve(unlisten);
    });
    expect(result.current.isWindowMaximized).toBe(false);

    windowMock.isMaximized.mockResolvedValue(true);
    await act(async () => {
      resized.callback?.();
    });
    expect(result.current.isWindowMaximized).toBe(true);

    expect(unlisten).not.toHaveBeenCalled();
    unmount();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("syncs decorations only once settings have loaded", async () => {
    const { rerender } = renderChrome({
      useAppWindowControls: false,
      settingsLoaded: false,
    });
    await flushPromises();
    expect(windowMock.setDecorations).not.toHaveBeenCalled();

    rerender({ useAppWindowControls: true, settingsLoaded: true });
    await waitFor(() =>
      expect(windowMock.setDecorations).toHaveBeenCalledWith(false),
    );

    rerender({ useAppWindowControls: false, settingsLoaded: true });
    await waitFor(() =>
      expect(windowMock.setDecorations).toHaveBeenLastCalledWith(true),
    );
    expect(windowMock.setDecorations).toHaveBeenCalledTimes(2);
  });

  it("runs the window controls and refreshes the maximized state", async () => {
    const { result } = renderChrome();
    await waitFor(() => expect(windowMock.onResized).toHaveBeenCalledTimes(1));

    await act(() => result.current.handleWindowMinimize());
    expect(windowMock.minimize).toHaveBeenCalledTimes(1);

    windowMock.isMaximized.mockResolvedValue(true);
    await act(() => result.current.handleWindowToggleMaximize());
    expect(windowMock.toggleMaximize).toHaveBeenCalledTimes(1);
    expect(result.current.isWindowMaximized).toBe(true);

    await act(() => result.current.handleWindowClose());
    expect(windowMock.close).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("toasts when a window control fails", async () => {
    const consoleErrorSpy = vi
      .spyOn(console, "error")
      .mockImplementation(() => {});
    windowMock.close.mockRejectedValue(new Error("denied"));
    const { result } = renderChrome();

    await act(() => result.current.handleWindowClose());

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).toHaveBeenCalledWith(
      expect.stringContaining("denied"),
    );
    consoleErrorSpy.mockRestore();
  });
});
