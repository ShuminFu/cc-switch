import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAutoCompact } from "@/hooks/useAutoCompact";

/** Minimal ResizeObserver stand-in that lets the test fire resize callbacks */
let fire: () => void = () => {};
class FakeResizeObserver {
  constructor(cb: () => void) {
    fire = cb;
  }
  observe() {}
  disconnect() {}
}

function element(scrollWidth: number, clientWidth: number) {
  const el = document.createElement("div");
  Object.defineProperty(el, "scrollWidth", {
    configurable: true,
    value: scrollWidth,
  });
  Object.defineProperty(el, "clientWidth", {
    configurable: true,
    value: clientWidth,
  });
  return el;
}

function resize(el: HTMLDivElement, scrollWidth: number, clientWidth: number) {
  Object.defineProperty(el, "scrollWidth", {
    configurable: true,
    value: scrollWidth,
  });
  Object.defineProperty(el, "clientWidth", {
    configurable: true,
    value: clientWidth,
  });
  act(() => fire());
}

describe("useAutoCompact (INFRA-12)", () => {
  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("compacts on overflow and expands only once the normal width fits again", () => {
    const el = element(300, 300);
    const { result } = renderHook(() => useAutoCompact({ current: el }));
    expect(result.current).toBe(false);

    resize(el, 300, 300); // fits → stays normal
    expect(result.current).toBe(false);

    resize(el, 400, 300); // overflow → compact (normal width 400 remembered)
    expect(result.current).toBe(true);

    resize(el, 350, 350); // still narrower than 400 → stay compact
    expect(result.current).toBe(true);

    resize(el, 420, 420); // room for the normal layout → expand
    expect(result.current).toBe(false);

    // Resize events during the 250 ms expand animation are ignored
    resize(el, 500, 300);
    expect(result.current).toBe(false);
    vi.advanceTimersByTime(300);
    resize(el, 500, 300);
    expect(result.current).toBe(true);
  });

  it("does nothing without a container", () => {
    const { result } = renderHook(() => useAutoCompact({ current: null }));
    expect(result.current).toBe(false);
  });
});
