import { act, render } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { failTauriListen, tauriListenerCount } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/lib/api/mcp", () => ({
  mcpApi: { getHealth: vi.fn().mockResolvedValue({}) },
}));

import { DeepLinkImportHost } from "@/components/DeepLinkImportHost";
import { McpHealthBadge } from "@/components/mcp/McpHealth";
import { useUsageEventBridge } from "@/hooks/useUsageEventBridge";
import { useProxyEvents } from "@/hooks/useProxyEvents";
import { useTauriEvent } from "@/hooks/useTauriEvent";

function Subscribers() {
  useUsageEventBridge();
  useProxyEvents();
  useTauriEvent("sync-remote-merged", () => undefined);
  return (
    <>
      <DeepLinkImportHost />
      <McpHealthBadge serverId="s1" />
    </>
  );
}

const EVENTS = [
  "deeplink-import",
  "deeplink-error",
  "usage-log-recorded",
  "mcp-health-updated",
  "proxy-state-changed",
  "sync-remote-merged",
];

function renderSubscribers() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <Subscribers />
    </QueryClientProvider>,
  );
}

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

describe("Tauri event subscriptions handle failure (CCS-1030)", () => {
  const unhandled = vi.fn();
  beforeEach(() => {
    unhandled.mockReset();
    process.on("unhandledRejection", unhandled);
  });
  afterEach(() => {
    process.off("unhandledRejection", unhandled);
  });

  it("a rejecting listen() leaves no unhandled rejection, also on unmount", async () => {
    failTauriListen(new Error("not in tauri"));
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => {});

    const { unmount } = renderSubscribers();
    await settle();
    unmount();
    await settle();

    expect(unhandled).not.toHaveBeenCalled();
    expect(consoleError).toHaveBeenCalledWith(
      "Failed to subscribe to deeplink-import",
      expect.any(Error),
    );
    consoleError.mockRestore();
  });

  it("subscribes on mount and unsubscribes on unmount", async () => {
    const { unmount } = renderSubscribers();
    await settle();
    for (const event of EVENTS) {
      expect(tauriListenerCount(event), event).toBeGreaterThan(0);
    }
    unmount();
    await settle();
    for (const event of EVENTS) {
      expect(tauriListenerCount(event), event).toBe(0);
    }
    expect(unhandled).not.toHaveBeenCalled();
  });

  it("unsubscribes a subscription that resolves after unmount", async () => {
    const { unmount } = renderSubscribers();
    // Unmount before the listen() promises settle.
    unmount();
    await settle();
    for (const event of EVENTS) {
      expect(tauriListenerCount(event), event).toBe(0);
    }
  });
});
