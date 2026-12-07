import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { emitTauriEvent } from "../msw/tauriMocks";

/** Let the async `listen` registration settle (and pending rejections run). */
const flush = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });

describe("useTauriEvent", () => {
  const unhandled = vi.fn();

  afterEach(() => {
    process.off("unhandledRejection", unhandled);
    unhandled.mockReset();
  });

  it("delivers the payload to the latest handler", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const { rerender } = renderHook(
      ({ handler }) => useTauriEvent("test-event-deliver", handler),
      { initialProps: { handler: first } },
    );
    await flush();

    rerender({ handler: second });
    emitTauriEvent("test-event-deliver", { value: 1 });

    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledWith({ value: 1 });
  });

  it("async handler rejection is caught and logged", async () => {
    process.on("unhandledRejection", unhandled);
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    const failure = new Error("async boom");
    renderHook(() =>
      useTauriEvent("test-event-reject", async () => {
        throw failure;
      }),
    );
    await flush();

    emitTauriEvent("test-event-reject", null);
    await flush();

    expect(consoleSpy).toHaveBeenCalledWith(
      expect.stringContaining("test-event-reject"),
      failure,
    );
    expect(unhandled).not.toHaveBeenCalled();
    consoleSpy.mockRestore();
  });

  it("sync handler throw is caught and logged", async () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    const failure = new Error("sync boom");
    renderHook(() =>
      useTauriEvent("test-event-throw", () => {
        throw failure;
      }),
    );
    await flush();

    expect(() => emitTauriEvent("test-event-throw", null)).not.toThrow();
    expect(consoleSpy).toHaveBeenCalledWith(
      expect.stringContaining("test-event-throw"),
      failure,
    );
    consoleSpy.mockRestore();
  });

  it("stops delivering after unmount", async () => {
    const handler = vi.fn();
    const { unmount } = renderHook(() =>
      useTauriEvent("test-event-unmount", handler),
    );
    await flush();
    unmount();

    emitTauriEvent("test-event-unmount", null);
    expect(handler).not.toHaveBeenCalled();
  });
});
