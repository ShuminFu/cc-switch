import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import { invalidateProviderScope, queryKeys } from "@/lib/query/keys";

describe("invalidateProviderScope (CCS-121)", () => {
  it("invalidates the provider list and failover lists of the given app only", async () => {
    const queryClient = new QueryClient();
    queryClient.setQueryData(queryKeys.providers.list("claude"), {});
    queryClient.setQueryData(queryKeys.failover.queue("claude"), []);
    queryClient.setQueryData(
      queryKeys.failover.availableProviders("claude"),
      [],
    );
    queryClient.setQueryData(queryKeys.providers.list("codex"), {});
    queryClient.setQueryData(queryKeys.failover.queue("codex"), []);

    await invalidateProviderScope(queryClient, "claude");

    const isInvalidated = (key: readonly unknown[]) =>
      queryClient.getQueryState(key)?.isInvalidated;

    expect(isInvalidated(queryKeys.providers.list("claude"))).toBe(true);
    expect(isInvalidated(queryKeys.failover.queue("claude"))).toBe(true);
    expect(
      isInvalidated(queryKeys.failover.availableProviders("claude")),
    ).toBe(true);
    expect(isInvalidated(queryKeys.providers.list("codex"))).toBe(false);
    expect(isInvalidated(queryKeys.failover.queue("codex"))).toBe(false);
  });

  it("keeps the historical key shapes", () => {
    expect(queryKeys.providers.list("claude")).toEqual(["providers", "claude"]);
    expect(queryKeys.proxy.status).toEqual(["proxyStatus"]);
    expect(queryKeys.mcp.all).toEqual(["mcp", "all"]);
  });
});
