import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SKIP_SAVE, useAutoSave } from "@/hooks/useAutoSave";
import { parseIntInRange } from "@/utils/parseIntInRange";

describe("useAutoSave (UX-08)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("debounces: one save after edits settle, status pending -> saved", async () => {
    const save = vi.fn().mockResolvedValue(undefined);
    const { result } = renderHook(() => useAutoSave(save, 500));
    expect(result.current.status).toBe("idle");

    act(() => result.current.schedule());
    act(() => result.current.schedule());
    expect(result.current.status).toBe("pending");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(499);
    });
    expect(save).not.toHaveBeenCalled();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(save).toHaveBeenCalledTimes(1);
    expect(result.current.status).toBe("saved");
  });

  it("commit saves at once and cancels a pending timer", async () => {
    const save = vi.fn().mockResolvedValue(undefined);
    const { result } = renderHook(() => useAutoSave(save, 500));
    act(() => result.current.schedule());
    await act(() => result.current.commit());
    expect(save).toHaveBeenCalledTimes(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("SKIP_SAVE (invalid / unchanged input) returns to idle", async () => {
    const { result } = renderHook(() => useAutoSave(() => SKIP_SAVE, 100));
    await act(() => result.current.commit());
    expect(result.current.status).toBe("idle");
  });

  it("a failed save shows the error; a later success clears it", async () => {
    const save = vi
      .fn()
      .mockRejectedValueOnce(new Error("disk full"))
      .mockResolvedValue(undefined);
    const { result } = renderHook(() => useAutoSave(save, 100));
    await act(() => result.current.commit());
    expect(result.current.status).toBe("error");
    expect(result.current.error).toBe("disk full");
    await act(() => result.current.commit());
    expect(result.current.status).toBe("saved");
    expect(result.current.error).toBeNull();
  });

  it("cancel drops a pending save", async () => {
    const save = vi.fn();
    const { result } = renderHook(() => useAutoSave(save, 100));
    act(() => result.current.schedule());
    act(() => result.current.cancel());
    expect(result.current.status).toBe("idle");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(500);
    });
    expect(save).not.toHaveBeenCalled();
  });

  it("flushes a pending save on unmount, with the latest values", () => {
    const save = vi.fn();
    const { result, rerender, unmount } = renderHook(
      ({ value }) => useAutoSave(() => save(value), 1000),
      { initialProps: { value: 1 } },
    );
    act(() => result.current.schedule());
    rerender({ value: 2 });
    unmount();
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith(2);
  });

  it("unmount without a pending save does nothing", () => {
    const save = vi.fn();
    const { unmount } = renderHook(() => useAutoSave(save, 1000));
    unmount();
    expect(save).not.toHaveBeenCalled();
  });
});

describe("parseIntInRange", () => {
  it.each([
    ["5", 5],
    [" 7 ", 7],
    ["0", 0],
    ["", null],
    ["1.5", null],
    ["abc", null],
    ["11", null],
    ["-1", null],
  ])("%s -> %s (range 0-10)", (value, expected) => {
    expect(parseIntInRange(value, 0, 10)).toBe(expected);
  });
});
