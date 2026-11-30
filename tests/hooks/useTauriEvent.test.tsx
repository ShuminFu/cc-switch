import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

type Handler = (event: { payload: unknown }) => void;
const handlers = new Map<string, Handler>();
const unlisten = vi.fn();

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: Handler) => {
    handlers.set(name, handler);
    return () => {
      handlers.delete(name);
      unlisten();
    };
  }),
}));

import { useTauriEvent } from "@/hooks/useTauriEvent";

describe("useTauriEvent (INFRA-12)", () => {
  afterEach(() => {
    handlers.clear();
    unlisten.mockReset();
  });

  it("delivers payloads to the latest handler and unsubscribes on unmount", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const { rerender, unmount } = renderHook(
      ({ handler }) => useTauriEvent<number>("demo-event", handler),
      { initialProps: { handler: first } },
    );

    await waitFor(() => expect(handlers.has("demo-event")).toBe(true));
    handlers.get("demo-event")!({ payload: 1 });
    expect(first).toHaveBeenCalledWith(1);

    // 更换 handler 不会重新订阅，但新的 handler 生效
    rerender({ handler: second });
    handlers.get("demo-event")!({ payload: 2 });
    expect(second).toHaveBeenCalledWith(2);
    expect(first).toHaveBeenCalledTimes(1);

    unmount();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("unsubscribes immediately when unmounted before listen resolves", async () => {
    const { unmount } = renderHook(() => useTauriEvent("late-event", vi.fn()));
    unmount();
    await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1));
  });
});
