import { afterEach, describe, expect, it, vi } from "vitest";
import { isModKey, modLabel } from "@/lib/platform";

const setUserAgent = (ua: string) =>
  vi.spyOn(window.navigator, "userAgent", "get").mockReturnValue(ua);

describe("platform modifier helpers (UX-22)", () => {
  afterEach(() => vi.restoreAllMocks());

  it("uses Ctrl on Linux and ignores the Meta key", () => {
    setUserAgent("Mozilla/5.0 (X11; Linux x86_64)");
    expect(modLabel()).toBe("Ctrl");
    expect(isModKey({ ctrlKey: true, metaKey: false })).toBe(true);
    expect(isModKey({ ctrlKey: false, metaKey: true })).toBe(false);
  });

  it("uses ⌘ on macOS", () => {
    setUserAgent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)");
    expect(modLabel()).toBe("⌘");
    expect(isModKey({ ctrlKey: false, metaKey: true })).toBe(true);
    expect(isModKey({ ctrlKey: true, metaKey: false })).toBe(false);
  });
});
