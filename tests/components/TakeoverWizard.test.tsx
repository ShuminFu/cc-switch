import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const { proxy, failover, proxyApi } = vi.hoisted(() => ({
  proxy: {
    isRunning: false,
    takeoverStatus: {} as Record<string, boolean>,
    startProxyServer: vi.fn(),
    stopWithRestore: vi.fn(),
    setTakeoverForApp: vi.fn(),
  },
  failover: {
    getFailoverQueue: vi.fn(),
    getAutoFailoverEnabled: vi.fn(),
    addToFailoverQueue: vi.fn(),
    removeFromFailoverQueue: vi.fn(),
    setAutoFailoverEnabled: vi.fn(),
  },
  proxyApi: {
    getProxyStatus: vi.fn(),
    getProxyTakeoverStatus: vi.fn(),
  },
}));
vi.mock("@/hooks/useProxyStatus", () => ({ useProxyStatus: () => proxy }));

vi.mock("@/lib/api/failover", () => ({ failoverApi: failover }));

vi.mock("@/lib/api/proxy", () => ({ proxyApi }));

vi.mock("@/lib/query/queries", () => ({
  useProvidersQuery: () => ({
    data: {
      currentProviderId: "a",
      providers: {
        a: { id: "a", name: "Alpha", settingsConfig: {}, sortIndex: 0 },
        b: { id: "b", name: "Beta", settingsConfig: {}, sortIndex: 1 },
      },
    },
  }),
}));

import { TakeoverWizard } from "@/components/proxy/TakeoverWizard";

const renderWizard = (onOpenChange = vi.fn()) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TakeoverWizard open onOpenChange={onOpenChange} />
    </QueryClientProvider>,
  );

/** The primary (last) footer button. */
const primary = () => {
  const footerButtons = screen
    .getByTestId("takeover-wizard")
    .querySelectorAll("button");
  return footerButtons[footerButtons.length - 1] as HTMLButtonElement;
};

describe("TakeoverWizard (UX-F1)", () => {
  beforeEach(() => {
    proxy.isRunning = false;
    proxy.takeoverStatus = {};
    proxy.startProxyServer.mockReset().mockImplementation(async () => {
      proxy.isRunning = true;
    });
    proxy.stopWithRestore.mockReset().mockResolvedValue(undefined);
    proxy.setTakeoverForApp.mockReset().mockResolvedValue(undefined);
    failover.getFailoverQueue.mockReset().mockResolvedValue([]);
    failover.getAutoFailoverEnabled.mockReset().mockResolvedValue(false);
    failover.addToFailoverQueue.mockReset().mockResolvedValue(undefined);
    failover.removeFromFailoverQueue.mockReset().mockResolvedValue(undefined);
    failover.setAutoFailoverEnabled.mockReset().mockResolvedValue(undefined);
    proxyApi.getProxyStatus.mockReset().mockResolvedValue({ running: true });
    proxyApi.getProxyTakeoverStatus
      .mockReset()
      .mockResolvedValue({ claude: true });
  });

  it("walks proxy → apps → failover → checklist with existing commands", async () => {
    renderWizard();
    await waitFor(() => expect(failover.getFailoverQueue).toHaveBeenCalled());

    // Step 1: start the proxy.
    fireEvent.click(primary());
    await waitFor(() => expect(proxy.startProxyServer).toHaveBeenCalled());

    // Step 2: Claude is preselected; take it over.
    await screen.findByLabelText("Claude");
    fireEvent.click(primary());
    await waitFor(() =>
      expect(proxy.setTakeoverForApp).toHaveBeenCalledWith({
        appType: "claude",
        enabled: true,
      }),
    );

    // Step 3: pick Beta as a failover provider and enable auto failover.
    fireEvent.click(await screen.findByLabelText("Beta"));
    fireEvent.click(screen.getByRole("switch"));
    fireEvent.click(primary());
    await waitFor(() =>
      expect(failover.addToFailoverQueue).toHaveBeenCalledWith("claude", "b"),
    );
    expect(failover.setAutoFailoverEnabled).toHaveBeenCalledWith(
      "claude",
      true,
    );

    // Step 4: checklist from fresh status.
    const checklist = await screen.findByTestId("takeover-checklist");
    expect(checklist.querySelectorAll("li").length).toBe(3);
  });

  it("restore everything stops the proxy with restore and closes", async () => {
    proxy.isRunning = true;
    const onOpenChange = vi.fn();
    renderWizard(onOpenChange);
    const restore = screen
      .getByTestId("takeover-wizard")
      .querySelectorAll("button")[0] as HTMLButtonElement;
    // first button may be the dialog close (X); find the restore one by class
    const restoreButton =
      Array.from(
        screen.getByTestId("takeover-wizard").querySelectorAll("button"),
      ).find((b) => b.className.includes("text-red")) ?? restore;
    fireEvent.click(restoreButton);
    await waitFor(() => expect(proxy.stopWithRestore).toHaveBeenCalled());
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});
