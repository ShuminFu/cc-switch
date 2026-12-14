import { act, render, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { useUsageEventBridge } from "@/hooks/useUsageEventBridge";
import { usageKeys } from "@/lib/query/keys";

const listeners = new Map<string, () => void>();

vi.mock("@tauri-apps/api/event", () => ({
  listen: async (eventName: string, handler: () => void) => {
    listeners.set(eventName, handler);
    return () => listeners.delete(eventName);
  },
}));

function Harness() {
  useUsageEventBridge();
  return null;
}

describe("useUsageEventBridge", () => {
  it("invalidates dashboard queries only, not pricing or limits", async () => {
    const client = new QueryClient();
    const keys = {
      summary: usageKeys.summary("today", undefined, undefined),
      trends: usageKeys.trends("today", undefined, undefined),
      logs: usageKeys.logs({ preset: "today" } as never, 0, 20),
      pricing: usageKeys.pricing(),
      limits: usageKeys.limits("p1", "claude"),
    };
    for (const key of Object.values(keys)) {
      client.setQueryData(key, { ok: true });
    }

    render(
      <QueryClientProvider client={client}>
        <Harness />
      </QueryClientProvider>,
    );
    await waitFor(() => expect(listeners.has("usage-log-recorded")).toBe(true));

    act(() => listeners.get("usage-log-recorded")!());

    const invalidated = (key: readonly unknown[]) =>
      client.getQueryState(key)?.isInvalidated;
    expect(invalidated(keys.summary)).toBe(true);
    expect(invalidated(keys.trends)).toBe(true);
    expect(invalidated(keys.logs)).toBe(true);
    expect(invalidated(keys.pricing)).toBe(false);
    expect(invalidated(keys.limits)).toBe(false);
  });
});
