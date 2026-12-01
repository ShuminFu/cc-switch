import { afterEach, describe, expect, it, vi } from "vitest";
import {
  QueryClient,
  QueryObserver,
  focusManager,
} from "@tanstack/react-query";
import { installFocusRefetchProbe } from "@/lib/query/focusRefetchProbe";
import { queryClient as appQueryClient } from "@/lib/query/queryClient";

describe("installFocusRefetchProbe (REF-03)", () => {
  afterEach(() => {
    vi.useRealTimers();
    focusManager.setFocused(undefined);
  });

  it("counts the queries a window focus refetches, using the app defaults", async () => {
    vi.useFakeTimers();
    const client = new QueryClient({
      defaultOptions: appQueryClient.getDefaultOptions(),
    });
    client.mount();
    const fresh = vi.fn().mockResolvedValue(1);
    const live = vi.fn().mockResolvedValue(2);
    const observers = [
      new QueryObserver(client, { queryKey: ["fresh"], queryFn: fresh }),
      // 与供应商列表相同：staleTime 0，聚焦时总是重取
      new QueryObserver(client, {
        queryKey: ["live"],
        queryFn: live,
        staleTime: 0,
      }),
    ];
    const unsubscribers = observers.map((o) => o.subscribe(() => {}));
    await vi.advanceTimersByTimeAsync(10);
    expect(fresh).toHaveBeenCalledTimes(1);

    const report = vi.fn();
    const uninstall = installFocusRefetchProbe(client, {
      windowMs: 1000,
      report,
    });

    focusManager.setFocused(false);
    focusManager.setFocused(true);
    await vi.advanceTimersByTimeAsync(1000);

    // 30 秒内的数据不随聚焦重取，只有 staleTime: 0 的查询会
    expect(report).toHaveBeenCalledWith({ count: 1, keys: ['["live"]'] });

    await vi.advanceTimersByTimeAsync(31_000);
    focusManager.setFocused(false);
    focusManager.setFocused(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(report).toHaveBeenLastCalledWith({
      count: 2,
      keys: expect.arrayContaining(['["fresh"]', '["live"]']),
    });

    uninstall();
    unsubscribers.forEach((u) => u());
    client.unmount();
  });
});
