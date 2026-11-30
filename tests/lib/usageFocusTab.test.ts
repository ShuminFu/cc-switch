import { describe, expect, it, vi } from "vitest";
import {
  USAGE_FOCUS_EVENT,
  requestUsageFocus,
  takePendingUsageFocus,
  takePendingUsageTab,
  type UsageFocusDetail,
} from "@/lib/usageFocus";

describe("UX-09: tray 'open request inspector'", () => {
  it("requests the Live tab and keeps it pending until consumed", () => {
    const seen = vi.fn();
    const onFocus = (e: Event) =>
      seen((e as CustomEvent<UsageFocusDetail>).detail);
    window.addEventListener(USAGE_FOCUS_EVENT, onFocus);
    requestUsageFocus(undefined, "live");
    window.removeEventListener(USAGE_FOCUS_EVENT, onFocus);

    expect(seen).toHaveBeenCalledWith({ appType: undefined, tab: "live" });
    expect(takePendingUsageFocus()).toBeUndefined();
    expect(takePendingUsageTab()).toBe("live");
    expect(takePendingUsageTab()).toBeUndefined();
  });

  it("keeps the CO-09 app filter behaviour", () => {
    requestUsageFocus("codex");
    expect(takePendingUsageFocus()).toBe("codex");
    expect(takePendingUsageTab()).toBeUndefined();
  });
});
