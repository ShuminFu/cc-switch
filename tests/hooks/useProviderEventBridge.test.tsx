import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { useProviderEventBridge } from "@/hooks/useProviderEventBridge";
import { useAutoFailoverEnabled } from "@/lib/query/failover";
import { emitTauriEvent } from "../msw/tauriMocks";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

function createWrapper() {
  const queryClient = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, queryClient };
}

/** Let the async `listen` registration inside useTauriEvent settle. */
const flushSubscriptions = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });

describe("useProviderEventBridge", () => {
  it("proxy-flags-changed invalidates failover and proxy config caches", async () => {
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

    renderHook(() => useProviderEventBridge(), { wrapper });
    await flushSubscriptions();

    act(() => {
      emitTauriEvent("proxy-flags-changed", {
        appType: "claude",
        proxyEnabled: true,
        autoFailoverEnabled: false,
        providerId: "claude-2",
      });
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["autoFailoverEnabled", "claude"],
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["appProxyConfig", "claude"],
    });
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["proxyStatus"] });
    // The settings form must never be reset by this event.
    expect(invalidateSpy).not.toHaveBeenCalledWith({
      queryKey: ["settings"],
    });
  });

  it("refreshes an observed failover flag to off without a focus change", async () => {
    let enabled = true;
    server.use(
      http.post("http://tauri.local/get_auto_failover_enabled", () =>
        HttpResponse.json(enabled),
      ),
    );
    const { wrapper } = createWrapper();

    const { result } = renderHook(
      () => {
        useProviderEventBridge();
        return useAutoFailoverEnabled("claude");
      },
      { wrapper },
    );
    await waitFor(() => expect(result.current.data).toBe(true));

    // The tray click turns auto-failover off in the backend, then emits.
    enabled = false;
    act(() => {
      emitTauriEvent("proxy-flags-changed", {
        appType: "claude",
        proxyEnabled: true,
        autoFailoverEnabled: false,
        providerId: "claude-2",
      });
    });

    await waitFor(() => expect(result.current.data).toBe(false));
  });

  it("provider-switched invalidates the event app providers", async () => {
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

    renderHook(() => useProviderEventBridge(), { wrapper });
    await flushSubscriptions();

    act(() => {
      emitTauriEvent("provider-switched", {
        appType: "codex",
        providerId: "codex-2",
        source: "failover",
      });
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["providers", "codex"],
    });

    act(() => {
      emitTauriEvent("provider-switched", {
        appType: "claude",
        providerId: "claude-2",
      });
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["providers", "claude"],
    });
    expect(invalidateSpy).toHaveBeenCalledTimes(2);
  });

  it("ignores events without an app type", async () => {
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

    renderHook(() => useProviderEventBridge(), { wrapper });
    await flushSubscriptions();

    act(() => {
      emitTauriEvent("provider-switched", null);
      emitTauriEvent("proxy-flags-changed", {});
    });

    expect(invalidateSpy).not.toHaveBeenCalled();
  });

  it("unsubscribes on unmount", async () => {
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

    const { unmount } = renderHook(() => useProviderEventBridge(), {
      wrapper,
    });
    await flushSubscriptions();
    unmount();

    emitTauriEvent("provider-switched", {
      appType: "claude",
      providerId: "claude-2",
    });
    emitTauriEvent("proxy-flags-changed", {
      appType: "claude",
      proxyEnabled: false,
      autoFailoverEnabled: false,
    });

    expect(invalidateSpy).not.toHaveBeenCalled();
  });
});
