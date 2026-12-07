import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useUsageEventBridge } from "@/hooks/useUsageEventBridge";
import { usageKeys } from "@/lib/query/usage";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

const renderBridge = () => {
  const queryClient = createTestQueryClient();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  const view = renderHook(() => useUsageEventBridge(), { wrapper });
  return { ...view, invalidateSpy };
};

const flushListenerRegistration = () =>
  act(async () => {
    await Promise.resolve();
  });

const emitBurst = async (count: number, spacingMs: number) => {
  for (let i = 0; i < count; i += 1) {
    emitTauriEvent("usage-log-recorded", null);
    if (spacingMs > 0) {
      await act(async () => {
        vi.advanceTimersByTime(spacingMs);
      });
    }
  }
};

describe("useUsageEventBridge", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("coalesces a burst of events into one dashboard invalidation 1s after the first", async () => {
    const { invalidateSpy } = renderBridge();
    await flushListenerRegistration();

    // 10 个事件分布在前 180ms 内
    await emitBurst(10, 20);
    expect(invalidateSpy).not.toHaveBeenCalled();

    await act(async () => {
      vi.advanceTimersByTime(999 - 200);
    });
    expect(invalidateSpy).not.toHaveBeenCalled();

    await act(async () => {
      vi.advanceTimersByTime(1);
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(1);
    const [filters, options] = invalidateSpy.mock.calls[0];
    expect(filters?.queryKey).toEqual(usageKeys.all);
    expect(options).toEqual({ cancelRefetch: false });

    await act(async () => {
      vi.advanceTimersByTime(5000);
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(1);
  });

  it("starts a new window for events after the previous refresh fired", async () => {
    const { invalidateSpy } = renderBridge();
    await flushListenerRegistration();

    emitTauriEvent("usage-log-recorded", null);
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(1);

    emitTauriEvent("usage-log-recorded", null);
    await act(async () => {
      vi.advanceTimersByTime(999);
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(1);
    await act(async () => {
      vi.advanceTimersByTime(1);
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(2);
  });

  it("does not invalidate after unmount", async () => {
    const { invalidateSpy, unmount } = renderBridge();
    await flushListenerRegistration();

    await emitBurst(10, 0);
    unmount();

    await act(async () => {
      vi.advanceTimersByTime(5000);
    });
    emitTauriEvent("usage-log-recorded", null);
    await act(async () => {
      vi.advanceTimersByTime(5000);
    });
    expect(invalidateSpy).not.toHaveBeenCalled();
  });
});
