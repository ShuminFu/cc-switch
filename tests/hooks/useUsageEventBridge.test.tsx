import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  USAGE_EVENT_THROTTLE_MS,
  useUsageEventBridge,
} from "@/hooks/useUsageEventBridge";
import { usageKeys } from "@/lib/query/usage";
import { emitTauriEvent } from "../msw/tauriMocks";

const EVENT = "usage-log-recorded";

const STATS_KEYS = [
  usageKeys.summary("today", undefined, undefined, undefined, true),
  usageKeys.summaryByApp("today", undefined, undefined, undefined, true),
  usageKeys.trends("today", undefined, undefined, undefined, true),
  usageKeys.providerStats("today", undefined, undefined, undefined, true),
  usageKeys.modelStats("today", undefined, undefined, undefined, true),
  usageKeys.logs({ preset: "today", liveEndTime: true }, 0, 20),
] as const;

const UNTOUCHED_KEYS = [
  ["usage", "pricing"],
  usageKeys.detail("r1"),
  usageKeys.script("p1", "claude"),
  usageKeys.limits("p1", "claude"),
] as const;

function setup() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  for (const key of [...STATS_KEYS, ...UNTOUCHED_KEYS]) {
    queryClient.setQueryData(key, { seeded: true });
  }
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  const hook = renderHook(() => useUsageEventBridge(), { wrapper });
  return { queryClient, invalidateSpy, ...hook };
}

/** Lets the async `listen` registration inside the effect settle. */
async function flushListen() {
  await act(async () => {
    await Promise.resolve();
  });
}

describe("useUsageEventBridge", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("throttles bursts to leading and trailing invalidation", async () => {
    const { invalidateSpy } = setup();
    await flushListen();

    // 10 events within 300 ms
    for (let i = 0; i < 10; i += 1) {
      act(() => emitTauriEvent(EVENT, null));
      act(() => {
        vi.advanceTimersByTime(30);
      });
    }
    // Leading call only so far.
    expect(invalidateSpy).toHaveBeenCalledTimes(1);

    act(() => {
      vi.advanceTimersByTime(USAGE_EVENT_THROTTLE_MS);
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(2);

    // Nothing else is pending.
    act(() => {
      vi.advanceTimersByTime(USAGE_EVENT_THROTTLE_MS * 5);
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(2);

    // A later, isolated event is again handled immediately (leading edge).
    act(() => emitTauriEvent(EVENT, null));
    expect(invalidateSpy).toHaveBeenCalledTimes(3);
  });

  it("does not stall when the wall clock moves backwards", async () => {
    const { invalidateSpy } = setup();
    await flushListen();

    act(() => emitTauriEvent(EVENT, null));
    expect(invalidateSpy).toHaveBeenCalledTimes(1);

    // Clock set back by an hour: the next event must not wait an hour.
    vi.setSystemTime(Date.now() - 60 * 60 * 1000);
    act(() => emitTauriEvent(EVENT, null));
    expect(invalidateSpy).toHaveBeenCalledTimes(2);
  });

  it("does not invalidate pricing, detail or usage scripts", async () => {
    const { queryClient } = setup();
    await flushListen();

    act(() => emitTauriEvent(EVENT, null));

    for (const key of STATS_KEYS) {
      expect(
        queryClient.getQueryState(key)?.isInvalidated,
        String(key[1]),
      ).toBe(true);
    }
    for (const key of UNTOUCHED_KEYS) {
      expect(queryClient.getQueryState(key)?.isInvalidated, key.join("/")).toBe(
        false,
      );
    }
  });

  it("clears the pending trailing call on unmount", async () => {
    const { invalidateSpy, unmount } = setup();
    await flushListen();

    act(() => emitTauriEvent(EVENT, null));
    // Other timers (e.g. react-query gc timers) exist too: compare deltas.
    const timersBefore = vi.getTimerCount();
    act(() => emitTauriEvent(EVENT, null));
    expect(invalidateSpy).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(timersBefore + 1);

    unmount();
    expect(vi.getTimerCount()).toBe(timersBefore);

    act(() => {
      vi.advanceTimersByTime(USAGE_EVENT_THROTTLE_MS * 2);
    });
    // Listener is gone as well.
    emitTauriEvent(EVENT, null);
    expect(invalidateSpy).toHaveBeenCalledTimes(1);
  });
});
