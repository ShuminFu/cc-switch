import type { ReactNode } from "react";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";

type Handler = (event: { payload: unknown }) => void;
const handlers = vi.hoisted(() => new Map<string, Handler>());
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: Handler) => {
    handlers.set(name, handler);
    return () => handlers.delete(name);
  }),
}));

import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { usageKeys } from "@/lib/query/usage";
import { subscriptionKeys } from "@/lib/query/subscription";
import { usageInsightKeys } from "@/lib/query/usageInsights";

describe("useUsageCacheBridge (INFRA-12)", () => {
  it("copies backend usage-cache events into the React Query cache", async () => {
    const client = createTestQueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const { unmount } = renderHook(() => useUsageCacheBridge(), { wrapper });
    await waitFor(() => expect(handlers.has("usage-cache-updated")).toBe(true));
    const emit = (payload: unknown) =>
      handlers.get("usage-cache-updated")!({ payload });

    const script = { success: true, data: [{ remaining: 5 }] };
    emit({ kind: "script", appType: "claude", providerId: "p1", data: script });
    expect(client.getQueryData(usageKeys.script("p1", "claude"))).toEqual(
      script,
    );

    const quota = { success: true, tiers: [] };
    const invalidate = vi.spyOn(client, "invalidateQueries");
    emit({ kind: "subscription", appType: "codex", data: quota });
    expect(client.getQueryData(subscriptionKeys.quota("codex"))).toEqual(quota);
    // The trend chart's quota windows read the same cache and skip focus
    // refetches (REF-03), so the event refreshes them.
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: usageInsightKeys.quotaWindowsAll,
    });
    expect(usageInsightKeys.quotaWindows("codex").slice(0, 3)).toEqual(
      usageInsightKeys.quotaWindowsAll,
    );

    // 未知 kind 不写入任何缓存
    const before = client.getQueryCache().getAll().length;
    emit({ kind: "other", appType: "claude", data: {} });
    expect(client.getQueryCache().getAll().length).toBe(before);

    unmount();
    await waitFor(() =>
      expect(handlers.has("usage-cache-updated")).toBe(false),
    );
  });
});
