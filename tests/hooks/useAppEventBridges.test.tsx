import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import type { AppId } from "@/lib/api";
import { useAppEventBridges } from "@/hooks/useAppEventBridges";
import { emitTauriEvent } from "../msw/tauriMocks";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const { toastErrorMock, toastWarningMock } = vi.hoisted(() => ({
  toastErrorMock: vi.fn(),
  toastWarningMock: vi.fn(),
}));

vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
  },
}));

const renderBridges = (activeApp: AppId = "claude") => {
  const queryClient = createTestQueryClient();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const refetchProviders = vi.fn().mockResolvedValue(undefined);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  const view = renderHook(
    (props: { activeApp: AppId }) =>
      useAppEventBridges({ activeApp: props.activeApp, refetchProviders }),
    { wrapper, initialProps: { activeApp } },
  );
  return { ...view, invalidateSpy, refetchProviders };
};

const flushListenerRegistration = () =>
  act(async () => {
    await Promise.resolve();
  });

const invalidatedKeys = (
  spy: ReturnType<typeof renderBridges>["invalidateSpy"],
) => spy.mock.calls.map(([filters]) => filters?.queryKey);

describe("useAppEventBridges", () => {
  beforeEach(() => {
    toastErrorMock.mockReset();
    toastWarningMock.mockReset();
  });

  it("refetches providers only for switches of the active app", async () => {
    const { refetchProviders, rerender } = renderBridges("claude");
    await flushListenerRegistration();

    emitTauriEvent("provider-switched", { appType: "codex", providerId: "c" });
    await flushListenerRegistration();
    expect(refetchProviders).not.toHaveBeenCalled();

    emitTauriEvent("provider-switched", { appType: "claude", providerId: "a" });
    await waitFor(() => expect(refetchProviders).toHaveBeenCalledTimes(1));

    rerender({ activeApp: "codex" });
    emitTauriEvent("provider-switched", { appType: "codex", providerId: "c" });
    await waitFor(() => expect(refetchProviders).toHaveBeenCalledTimes(2));

    expect(() => emitTauriEvent("provider-switched", null)).not.toThrow();
    await flushListenerRegistration();
    expect(refetchProviders).toHaveBeenCalledTimes(2);
  });

  it("refreshes providers and the tray menu after a universal provider sync", async () => {
    let trayUpdates = 0;
    server.use(
      http.post("http://tauri.local/update_tray_menu", () => {
        trayUpdates += 1;
        return HttpResponse.json(true);
      }),
    );
    const { invalidateSpy } = renderBridges();
    await flushListenerRegistration();

    emitTauriEvent("universal-provider-synced", { id: "u1" });

    await waitFor(() => expect(trayUpdates).toBe(1));
    expect(invalidatedKeys(invalidateSpy)).toEqual([["providers"]]);
  });

  it("invalidates the profile-dependent caches after a profile is applied", async () => {
    const { invalidateSpy } = renderBridges();
    await flushListenerRegistration();

    emitTauriEvent("profile-applied", { profileId: "p1" });

    await waitFor(() => expect(invalidateSpy).toHaveBeenCalledTimes(7));
    expect(invalidatedKeys(invalidateSpy)).toEqual(
      expect.arrayContaining([
        ["profiles"],
        ["mcp", "all"],
        ["skills", "installed"],
        ["skills", "unmanaged"],
        ["proxyTakeoverStatus"],
        ["proxyStatus"],
        ["providers", "claude-desktop"],
      ]),
    );
  });

  it.each([
    ["webdav-sync-status-updated", "settings.webdavSync"],
    ["s3-sync-status-updated", "settings.s3Sync"],
  ] as const)(
    "%s refreshes settings and toasts only for automatic sync problems",
    async (event, keyPrefix) => {
      const { invalidateSpy } = renderBridges();
      await flushListenerRegistration();

      emitTauriEvent(event, null);
      emitTauriEvent(event, { source: "manual", status: "error" });
      emitTauriEvent(event, { source: "auto", status: "success" });
      await waitFor(() => expect(invalidateSpy).toHaveBeenCalledTimes(3));
      expect(invalidatedKeys(invalidateSpy)).toEqual([
        ["settings"],
        ["settings"],
        ["settings"],
      ]);
      expect(toastErrorMock).not.toHaveBeenCalled();
      expect(toastWarningMock).not.toHaveBeenCalled();

      emitTauriEvent(event, {
        source: "auto",
        status: "conflict",
        deviceName: "Laptop",
        firstOccurrence: true,
      });
      emitTauriEvent(event, {
        source: "auto",
        status: "conflict",
        deviceName: "Laptop",
        firstOccurrence: false,
      });
      emitTauriEvent(event, {
        source: "auto",
        status: "error",
        error: "network timeout",
      });

      await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
      expect(toastErrorMock).toHaveBeenCalledWith(
        `${keyPrefix}.autoSyncFailedToast`,
      );
      expect(toastWarningMock).toHaveBeenCalledTimes(1);
      expect(toastWarningMock).toHaveBeenCalledWith(
        `${keyPrefix}.autoSyncConflictToast`,
      );
    },
  );

  it("warns when the proxy would take over an official provider", async () => {
    renderBridges();
    await flushListenerRegistration();

    emitTauriEvent("proxy-official-warning", {
      appType: "claude",
      providerName: "Anthropic",
    });

    await waitFor(() => expect(toastWarningMock).toHaveBeenCalledTimes(1));
    expect(toastWarningMock).toHaveBeenCalledWith(
      expect.stringContaining("Anthropic"),
      { duration: 8000 },
    );
  });

  it("stops handling events after unmount", async () => {
    const { invalidateSpy, refetchProviders, unmount } = renderBridges();
    await flushListenerRegistration();
    unmount();

    emitTauriEvent("provider-switched", { appType: "claude" });
    emitTauriEvent("profile-applied", null);
    emitTauriEvent("webdav-sync-status-updated", {
      source: "auto",
      status: "error",
    });
    await flushListenerRegistration();

    expect(refetchProviders).not.toHaveBeenCalled();
    expect(invalidateSpy).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });
});
