import { renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { emitTauriEvent } from "../msw/tauriMocks";

describe("useTauriEvent", () => {
  it("delivers event payloads to the latest handler", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const { rerender } = renderHook(
      ({ handler }) => useTauriEvent<{ n: number }>("test-event", handler),
      { initialProps: { handler: first } },
    );

    await waitFor(() => {
      emitTauriEvent("test-event", { n: 1 });
      expect(first).toHaveBeenCalledWith({ n: 1 });
    });

    rerender({ handler: second });
    emitTauriEvent("test-event", { n: 2 });
    expect(second).toHaveBeenCalledWith({ n: 2 });
    expect(first).not.toHaveBeenCalledWith({ n: 2 });
  });

  it("stops listening after unmount", async () => {
    const handler = vi.fn();
    const { unmount } = renderHook(() =>
      useTauriEvent("unmount-event", handler),
    );

    await waitFor(() => {
      emitTauriEvent("unmount-event", "ping");
      expect(handler).toHaveBeenCalledTimes(1);
    });

    unmount();
    emitTauriEvent("unmount-event", "ping");
    expect(handler).toHaveBeenCalledTimes(1);
  });

  it("unsubscribes immediately when unmounted before registration resolves", async () => {
    const handler = vi.fn();
    const { unmount } = renderHook(() => useTauriEvent("early-event", handler));
    unmount();
    // Let the pending `listen` promise resolve.
    await new Promise((resolve) => setTimeout(resolve, 0));
    emitTauriEvent("early-event", "late");
    expect(handler).not.toHaveBeenCalled();
  });
});
