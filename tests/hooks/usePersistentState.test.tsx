import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { usePersistentState } from "@/hooks/usePersistentState";

const parse = (raw: unknown): number => (typeof raw === "number" ? raw : 0);

describe("usePersistentState", () => {
  afterEach(() => {
    localStorage.clear();
    vi.restoreAllMocks();
  });

  it("reads, writes and re-reads per key", () => {
    localStorage.setItem("k:a", "5");
    const { result, rerender } = renderHook(
      ({ k }) => usePersistentState(k, parse),
      { initialProps: { k: "k:a" } },
    );
    expect(result.current[0]).toBe(5);

    act(() => result.current[1]((n) => n + 1));
    expect(result.current[0]).toBe(6);
    expect(localStorage.getItem("k:a")).toBe("6");

    rerender({ k: "k:b" });
    expect(result.current[0]).toBe(0);
    act(() => result.current[1](9));
    expect(localStorage.getItem("k:b")).toBe("9");
    expect(localStorage.getItem("k:a")).toBe("6");

    rerender({ k: "k:a" });
    expect(result.current[0]).toBe(6);
  });

  it("falls back to defaults on corrupt data and survives storage errors", () => {
    localStorage.setItem("k:bad", "{not json");
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("quota");
    });
    const { result } = renderHook(() => usePersistentState("k:bad", parse));
    expect(result.current[0]).toBe(0);
    act(() => result.current[1](3));
    expect(result.current[0]).toBe(3);
  });
});
