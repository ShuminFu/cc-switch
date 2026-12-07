import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  FAILOVER_TOAST_DURATION_MS,
  failoverToastArgs,
} from "@/hooks/useFailoverNotifications";
import { useProviderEventBridge } from "@/hooks/useProviderEventBridge";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

const { toastWarningMock, translate } = vi.hoisted(() => {
  const appNames: Record<string, string> = { claude: "Claude", codex: "Codex" };
  return {
    toastWarningMock: vi.fn(),
    translate: (key: string, options?: Record<string, unknown>) => {
      if (key === "failover.switchedToast") {
        return `${String(options?.app)} switched to ${String(options?.name)}`;
      }
      if (key.startsWith("apps.")) {
        return appNames[key.slice("apps.".length)] ?? String(key);
      }
      return key;
    },
  };
});

vi.mock("sonner", () => ({
  toast: {
    warning: (...args: unknown[]) => toastWarningMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: translate }),
}));

function renderBridge() {
  const queryClient = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return renderHook(() => useProviderEventBridge(), { wrapper });
}

/** Let the async `listen` registration inside useTauriEvent settle. */
const flushSubscriptions = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });

describe("failover notifications", () => {
  beforeEach(() => {
    toastWarningMock.mockReset();
  });

  it("a failover event shows one warning toast naming the app and the new provider", async () => {
    // Shown whichever app tab is open: the bridge is app-independent.
    renderBridge();
    await flushSubscriptions();

    act(() => {
      emitTauriEvent("provider-switched", {
        appType: "codex",
        providerId: "relay-b",
        providerName: "Relay B",
        previousProviderId: "relay-a",
        source: "failover",
      });
    });

    expect(toastWarningMock).toHaveBeenCalledTimes(1);
    const [message, options] = toastWarningMock.mock.calls[0];
    expect(message).toContain("Relay B");
    expect(message).toContain("Codex");
    expect(options).toEqual({
      id: "failover-codex",
      duration: FAILOVER_TOAST_DURATION_MS,
    });
  });

  it("events without a failover source show no toast", async () => {
    renderBridge();
    await flushSubscriptions();

    act(() => {
      emitTauriEvent("provider-switched", {
        appType: "codex",
        providerId: "relay-b",
      });
      emitTauriEvent("provider-switched", {
        appType: "codex",
        providerId: "relay-b",
        source: "failoverEnabled",
      });
      emitTauriEvent("provider-switched", {
        appType: "claude",
        proxyEnabled: true,
        autoFailoverEnabled: false,
        providerId: "claude-2",
      });
    });

    expect(toastWarningMock).not.toHaveBeenCalled();
  });

  it("rapid failover events for the same app reuse one toast id", async () => {
    renderBridge();
    await flushSubscriptions();

    act(() => {
      for (const [id, name] of [
        ["relay-b", "Relay B"],
        ["relay-c", "Relay C"],
        ["relay-d", "Relay D"],
      ]) {
        emitTauriEvent("provider-switched", {
          appType: "codex",
          providerId: id,
          providerName: name,
          source: "failover",
        });
      }
    });

    expect(toastWarningMock).toHaveBeenCalledTimes(3);
    const ids = toastWarningMock.mock.calls.map(
      ([, options]) => (options as { id: string }).id,
    );
    expect(new Set(ids)).toEqual(new Set(["failover-codex"]));
    expect(toastWarningMock.mock.calls[2][0]).toContain("Relay D");
  });

  it("failoverToastArgs falls back to the provider id without a name", () => {
    const args = failoverToastArgs(
      { appType: "claude", providerId: "claude-2", source: "failover" },
      translate,
    );
    expect(args).toEqual([
      "Claude switched to claude-2",
      { id: "failover-claude", duration: FAILOVER_TOAST_DURATION_MS },
    ]);
    expect(failoverToastArgs(null, translate)).toBeNull();
    expect(
      failoverToastArgs(
        { appType: "claude", providerId: "claude-2", source: "tray" },
        translate,
      ),
    ).toBeNull();
  });
});
