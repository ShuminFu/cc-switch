/**
 * Unit tests for the small utility hooks that had none (TEST-18). Timing is
 * driven by fake timers, never real sleeps (TEST-10).
 */
import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useDarkMode } from "@/hooks/useDarkMode";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { emitTauriEvent } from "../msw/tauriMocks";

afterEach(() => {
  vi.useRealTimers();
  document.documentElement.classList.remove("dark");
});

describe("useLastValidValue", () => {
  it("keeps the last non-null value while the current one is null", () => {
    const { result, rerender } = renderHook(
      ({ value }: { value: string | null | undefined }) =>
        useLastValidValue(value),
      { initialProps: { value: null as string | null | undefined } },
    );
    expect(result.current).toBeNull();
    rerender({ value: "first" });
    expect(result.current).toBe("first");
    rerender({ value: null });
    expect(result.current).toBe("first");
    rerender({ value: undefined });
    expect(result.current).toBe("first");
    rerender({ value: "second" });
    expect(result.current).toBe("second");
  });
});

describe("useDarkMode", () => {
  it("follows the `dark` class on <html>", async () => {
    const { result } = renderHook(() => useDarkMode());
    expect(result.current).toBe(false);
    act(() => document.documentElement.classList.add("dark"));
    await waitFor(() => expect(result.current).toBe(true));
    act(() => document.documentElement.classList.remove("dark"));
    await waitFor(() => expect(result.current).toBe(false));
  });

  it("reads the initial state synchronously", () => {
    document.documentElement.classList.add("dark");
    const { result } = renderHook(() => useDarkMode());
    expect(result.current).toBe(true);
  });
});

describe("useTauriEvent", () => {
  it("delivers payloads to the latest handler and unsubscribes on unmount", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const { rerender, unmount } = renderHook(
      ({ handler }) => useTauriEvent("profile-applied", handler),
      { initialProps: { handler: first } },
    );
    // Registration is async; wait until the listener is live.
    await waitFor(() => {
      emitTauriEvent("profile-applied", { n: 0 });
      expect(first).toHaveBeenCalled();
    });
    first.mockClear();

    rerender({ handler: second });
    emitTauriEvent("profile-applied", { n: 1 });
    expect(second).toHaveBeenCalledWith({ n: 1 });
    expect(first).not.toHaveBeenCalled();

    unmount();
    emitTauriEvent("profile-applied", { n: 2 });
    expect(second).toHaveBeenCalledTimes(1);
  });

  it("ignores events with another name", async () => {
    const handler = vi.fn();
    renderHook(() => useTauriEvent("profile-applied", handler));
    await act(async () => {});
    emitTauriEvent("usage-log-recorded", {});
    expect(handler).not.toHaveBeenCalled();
  });
});
