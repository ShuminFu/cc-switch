import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { useAppEvents } from "@/app/useAppEvents";
import { queryKeys } from "@/lib/query/keys";
import { emitTauriEvent } from "../msw/tauriMocks";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("useAppEvents", () => {
  it("invalidates the settings query on provider-switched (CCS-061)", async () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
    renderHook(() => useAppEvents(), { wrapper });
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    invalidate.mockClear();

    await act(async () => {
      emitTauriEvent("provider-switched", {
        appType: "claude",
        providerId: "b",
        source: "failover",
      });
      await Promise.resolve();
      await Promise.resolve();
    });

    const keys = invalidate.mock.calls.map((call) => call[0]?.queryKey);
    expect(keys).toContainEqual(queryKeys.settings.all);
    expect(keys).toContainEqual(queryKeys.providers.byApp("claude"));
  });

  it("invalidates every switch-derived cache on provider-switched (CCS-070)", async () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
    renderHook(() => useAppEvents(), { wrapper });
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    invalidate.mockClear();

    await act(async () => {
      emitTauriEvent("provider-switched", {
        appType: "claude-desktop",
        providerId: "b",
        source: "tray",
      });
      await Promise.resolve();
      await Promise.resolve();
    });

    const keys = invalidate.mock.calls.map((call) => call[0]?.queryKey);
    expect(keys).toContainEqual(queryKeys.providers.byApp("claude-desktop"));
    expect(keys).toContainEqual(queryKeys.proxy.status);
    expect(keys).toContainEqual(queryKeys.providers.claudeDesktopStatus);
  });
});
