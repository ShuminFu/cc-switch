import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { useProxyFlagsBridge } from "@/hooks/useProxyFlagsBridge";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

const renderBridge = () => {
  const queryClient = createTestQueryClient();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  const view = renderHook(() => useProxyFlagsBridge(), { wrapper });
  return { ...view, invalidateSpy };
};

const flushListenerRegistration = () =>
  act(async () => {
    await Promise.resolve();
  });

const invalidatedKeys = (
  spy: ReturnType<typeof renderBridge>["invalidateSpy"],
) => spy.mock.calls.map(([filters]) => filters?.queryKey);

describe("useProxyFlagsBridge", () => {
  it("invalidates proxy and failover queries for the app in the payload", async () => {
    const { invalidateSpy } = renderBridge();
    await flushListenerRegistration();

    emitTauriEvent("proxy-flags-changed", {
      appType: "claude",
      proxyEnabled: true,
      autoFailoverEnabled: true,
      providerId: "p1",
    });

    await waitFor(() => expect(invalidateSpy).toHaveBeenCalledTimes(5));
    expect(invalidatedKeys(invalidateSpy)).toEqual(
      expect.arrayContaining([
        ["proxyStatus"],
        ["proxyTakeoverStatus"],
        ["autoFailoverEnabled", "claude"],
        ["failoverQueue", "claude"],
        ["availableProvidersForFailover", "claude"],
      ]),
    );
    expect(invalidatedKeys(invalidateSpy)).not.toContainEqual(
      expect.arrayContaining(["providers"]),
    );
  });

  it("falls back to prefix keys when the payload has no appType", async () => {
    const { invalidateSpy } = renderBridge();
    await flushListenerRegistration();

    emitTauriEvent("proxy-flags-changed", { proxyEnabled: false });

    await waitFor(() => expect(invalidateSpy).toHaveBeenCalledTimes(5));
    expect(invalidatedKeys(invalidateSpy)).toEqual(
      expect.arrayContaining([
        ["proxyStatus"],
        ["proxyTakeoverStatus"],
        ["autoFailoverEnabled"],
        ["failoverQueue"],
        ["availableProvidersForFailover"],
      ]),
    );
  });

  it("stops invalidating after unmount", async () => {
    const { invalidateSpy, unmount } = renderBridge();
    await flushListenerRegistration();

    emitTauriEvent("proxy-flags-changed", { appType: "codex" });
    await waitFor(() => expect(invalidateSpy).toHaveBeenCalledTimes(5));

    unmount();
    emitTauriEvent("proxy-flags-changed", { appType: "codex" });
    await flushListenerRegistration();

    expect(invalidateSpy).toHaveBeenCalledTimes(5);
  });

  it("does nothing when the event is never emitted", async () => {
    const { invalidateSpy } = renderBridge();
    await flushListenerRegistration();

    expect(invalidateSpy).not.toHaveBeenCalled();
  });
});
