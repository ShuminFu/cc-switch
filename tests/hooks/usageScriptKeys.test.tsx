import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { usageKeys, usageScriptKeys } from "@/lib/query/keys";
import type { UsageResult } from "@/types";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-292: usage-script results live under their own root, so dashboard
 * invalidations of `usageKeys.all` do not re-run provider scripts.
 */

const scriptResult: UsageResult = {
  success: true,
  data: [{ planName: "Pro", remaining: 12, unit: "USD" }],
};

describe("usage-script query keys (CCS-292)", () => {
  it("are left valid when usageKeys.all is invalidated", async () => {
    const client = createTestQueryClient();
    const scriptKey = usageScriptKeys.byProvider("p1", "claude");
    const summaryKey = usageKeys.summary("today", undefined, undefined);
    client.setQueryData(scriptKey, scriptResult);
    client.setQueryData(summaryKey, { totalRequests: 1 });

    await client.invalidateQueries({ queryKey: usageKeys.all });

    expect(client.getQueryState(summaryKey)?.isInvalidated).toBe(true);
    expect(client.getQueryState(scriptKey)?.isInvalidated).toBe(false);
  });

  it("receive the tray's usage-cache-updated results", async () => {
    const client = createTestQueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    renderHook(() => useUsageCacheBridge(), { wrapper });

    await act(async () => {
      emitTauriEvent("usage-cache-updated", {
        kind: "script",
        appType: "claude",
        providerId: "p1",
        data: scriptResult,
      });
    });

    expect(
      client.getQueryData(usageScriptKeys.byProvider("p1", "claude")),
    ).toEqual(scriptResult);
    // Nothing under the dashboard root, where the key used to live.
    expect(
      client.getQueryData([...usageKeys.all, "p1", "claude"]),
    ).toBeUndefined();
  });
});
