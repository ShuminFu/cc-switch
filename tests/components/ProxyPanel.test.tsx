import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import type { GlobalProxyConfig, ProxyStatus } from "@/types/proxy";
import { ProxyPanel } from "@/components/proxy/ProxyPanel";
import { isLoopbackAddress } from "@/components/proxy/useProxyPanelState";
import { APP_LABELS, PROXY_TAKEOVER_APP_IDS } from "@/config/appLabels";
import { createTestQueryClient } from "../utils/testQueryClient";

const { proxyApiMock, failoverApiMock, toastMock, proxyStatusMock } =
  vi.hoisted(() => ({
    proxyApiMock: {
      getProxyTakeoverStatus: vi.fn(),
      setProxyTakeoverForApp: vi.fn(),
      getGlobalProxyConfig: vi.fn(),
      updateGlobalProxyConfig: vi.fn(),
    },
    failoverApiMock: {
      getFailoverQueue: vi.fn(),
      getProviderHealth: vi.fn(),
      getProvidersHealth: vi.fn(),
    },
    toastMock: { success: vi.fn(), error: vi.fn() },
    proxyStatusMock: vi.fn(),
  }));

vi.mock("@/lib/api/proxy", () => ({ proxyApi: proxyApiMock }));
vi.mock("@/lib/api/failover", () => ({ failoverApi: failoverApiMock }));
vi.mock("sonner", () => ({ toast: toastMock }));
vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => proxyStatusMock(),
}));
// Has its own tests (ProxyAccessTokens.test.tsx).
vi.mock("@/components/proxy/ProxyAccessTokens", () => ({
  ProxyAccessTokens: () => null,
}));

const baseConfig: GlobalProxyConfig = {
  proxyEnabled: true,
  listenAddress: "127.0.0.1",
  listenPort: 15800,
  // Not the UI defaults (15721 / logging on), so tests can wait for the load.
  enableLogging: false,
};

const runningStatus: ProxyStatus = {
  running: true,
  address: "127.0.0.1",
  port: 15721,
  active_connections: 3,
  total_requests: 120,
  success_requests: 114,
  failed_requests: 6,
  success_rate: 95,
  uptime_seconds: 3725,
  current_provider: null,
  current_provider_id: null,
  last_request_at: null,
  last_error: null,
  failover_count: 0,
};

type Props = ComponentProps<typeof ProxyPanel>;

function renderPanel(overrides: Partial<Props> = {}) {
  const props: Props = {
    enableLocalProxy: true,
    onEnableLocalProxyChange: vi.fn(),
    onToggleProxy: vi.fn().mockResolvedValue(undefined),
    isProxyPending: false,
    ...overrides,
  };
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProxyPanel {...props} />
    </QueryClientProvider>,
  );
  return props;
}

/** The switch that belongs to the row labelled by `text`. */
function switchFor(text: string) {
  let el: HTMLElement | null = screen.getByText(text);
  while (el && within(el).queryAllByRole("switch").length !== 1) {
    el = el.parentElement;
  }
  if (!el) throw new Error(`no switch near ${text}`);
  return within(el).getByRole("switch");
}

const setRunning = (status: ProxyStatus | null) =>
  proxyStatusMock.mockReturnValue({
    status: status ?? undefined,
    isRunning: Boolean(status?.running),
  });

const [firstApp, secondApp] = PROXY_TAKEOVER_APP_IDS;

describe("ProxyPanel (QA-09)", () => {
  beforeEach(() => {
    // framer-motion measures layout via window.scrollTo (not in jsdom).
    window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;
    setRunning(null);
    proxyApiMock.getProxyTakeoverStatus.mockResolvedValue({
      [firstApp]: true,
    });
    proxyApiMock.setProxyTakeoverForApp.mockResolvedValue(undefined);
    proxyApiMock.getGlobalProxyConfig.mockResolvedValue(baseConfig);
    proxyApiMock.updateGlobalProxyConfig.mockResolvedValue(undefined);
    failoverApiMock.getFailoverQueue.mockResolvedValue([]);
    failoverApiMock.getProvidersHealth.mockResolvedValue([]);
  });

  describe("service switches", () => {
    it("toggles the proxy feature and the proxy service", () => {
      const props = renderPanel();

      fireEvent.click(
        screen.getByRole("switch", {
          name: "settings.advanced.proxy.enableFeature",
        }),
      );
      expect(props.onEnableLocalProxyChange).toHaveBeenCalledWith(false);

      const service = switchFor("proxyConfig.proxyEnabled");
      expect(service).not.toBeChecked();
      expect(
        screen.getByText("settings.advanced.proxy.stopped"),
      ).toBeInTheDocument();
      fireEvent.click(service);
      expect(props.onToggleProxy).toHaveBeenCalledWith(true);
    });

    it("locks the service switch while a start/stop is pending", () => {
      renderPanel({ isProxyPending: true });
      expect(switchFor("proxyConfig.proxyEnabled")).toBeDisabled();
    });

    it("hides takeover switches while the proxy is stopped", () => {
      renderPanel();
      expect(
        screen.queryByText("proxyConfig.appTakeover"),
      ).not.toBeInTheDocument();
      expect(screen.getByText("proxy.panel.stoppedTitle")).toBeInTheDocument();
    });
  });

  describe("takeover toggles (running)", () => {
    beforeEach(() => setRunning(runningStatus));

    it("shows each app's takeover state", async () => {
      renderPanel();
      await waitFor(() =>
        expect(switchFor(APP_LABELS[firstApp])).toBeChecked(),
      );
      expect(switchFor(APP_LABELS[secondApp])).not.toBeChecked();
      expect(switchFor("proxyConfig.proxyEnabled")).toBeChecked();
    });

    it("enables takeover for an app", async () => {
      renderPanel();
      fireEvent.click(switchFor(APP_LABELS[secondApp]));
      await waitFor(() =>
        expect(proxyApiMock.setProxyTakeoverForApp).toHaveBeenCalledWith(
          secondApp,
          true,
        ),
      );
      await waitFor(() =>
        expect(toastMock.success).toHaveBeenCalledWith(
          "proxy.takeover.enabled",
          { closeButton: true },
        ),
      );
    });

    it("disables takeover for an app", async () => {
      renderPanel();
      await waitFor(() =>
        expect(switchFor(APP_LABELS[firstApp])).toBeChecked(),
      );
      fireEvent.click(switchFor(APP_LABELS[firstApp]));
      await waitFor(() =>
        expect(proxyApiMock.setProxyTakeoverForApp).toHaveBeenCalledWith(
          firstApp,
          false,
        ),
      );
      await waitFor(() =>
        expect(toastMock.success).toHaveBeenCalledWith(
          "proxy.takeover.disabled",
          { closeButton: true },
        ),
      );
    });

    it("reports a failed takeover", async () => {
      proxyApiMock.setProxyTakeoverForApp.mockRejectedValue(
        new Error("settings.json is read-only"),
      );
      renderPanel();
      fireEvent.click(switchFor(APP_LABELS[secondApp]));
      await waitFor(() =>
        expect(toastMock.error).toHaveBeenCalledWith("proxy.takeover.failed"),
      );
    });

    it("toggles request logging", async () => {
      renderPanel();
      const logging = switchFor("proxy.settings.fields.enableLogging.label");
      await waitFor(() =>
        expect(proxyApiMock.getGlobalProxyConfig).toHaveBeenCalled(),
      );
      await waitFor(() => expect(logging).not.toBeChecked());
      fireEvent.click(logging);
      await waitFor(() =>
        expect(proxyApiMock.updateGlobalProxyConfig).toHaveBeenCalledWith({
          ...baseConfig,
          enableLogging: true,
        }),
      );
      await waitFor(() =>
        expect(toastMock.success).toHaveBeenCalledWith(
          "proxy.logging.enabled",
          { closeButton: true },
        ),
      );
    });

    it("reports a failed logging change", async () => {
      proxyApiMock.updateGlobalProxyConfig.mockRejectedValue(new Error("x"));
      renderPanel();
      await waitFor(() =>
        expect(
          switchFor("proxy.settings.fields.enableLogging.label"),
        ).not.toBeChecked(),
      );
      fireEvent.click(switchFor("proxy.settings.fields.enableLogging.label"));
      await waitFor(() =>
        expect(toastMock.error).toHaveBeenCalledWith("proxy.logging.failed"),
      );
    });

    it("shows address, stats, and copies the service URL", async () => {
      const writeText = vi.fn().mockResolvedValue(undefined);
      Object.defineProperty(navigator, "clipboard", {
        value: { writeText },
        configurable: true,
      });
      renderPanel();

      expect(screen.getByText("http://127.0.0.1:15721")).toBeInTheDocument();
      expect(screen.getByText("120")).toBeInTheDocument();
      expect(screen.getByText("95.0%")).toBeInTheDocument();
      expect(screen.getByText("1h 2m 5s")).toBeInTheDocument();
      expect(
        screen.getByText("proxy.panel.waitingFirstRequest"),
      ).toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: "common.copy" }));
      expect(writeText).toHaveBeenCalledWith("http://127.0.0.1:15721");
      expect(toastMock.success).toHaveBeenCalledWith(
        "proxy.panel.addressCopied",
        { closeButton: true },
      );
    });

    it("brackets IPv6 addresses and formats short uptimes", () => {
      setRunning({
        ...runningStatus,
        address: "::1",
        uptime_seconds: 125,
        success_rate: 50,
        current_provider: "Relay One",
      });
      renderPanel();
      expect(screen.getByText("http://[::1]:15721")).toBeInTheDocument();
      expect(screen.getByText("2m 5s")).toBeInTheDocument();
      expect(screen.getByText("Relay One")).toBeInTheDocument();
    });

    it("lists per-app active targets and the failover queue with the active one marked", async () => {
      setRunning({
        ...runningStatus,
        uptime_seconds: 9,
        active_targets: [
          { app_type: firstApp, provider_name: "Relay B", provider_id: "b" },
        ],
      });
      failoverApiMock.getFailoverQueue.mockImplementation(
        async (app: string) =>
          app === firstApp
            ? [
                { providerId: "a", providerName: "Relay A" },
                { providerId: "b", providerName: "Relay B" },
              ]
            : [],
      );
      renderPanel();

      expect(screen.getByText("9s")).toBeInTheDocument();
      expect(
        await screen.findByText("proxy.failoverQueue.title"),
      ).toBeInTheDocument();
      expect(screen.getByText("Relay A")).toBeInTheDocument();
      // Relay B is both the active target and queue P2.
      expect(screen.getAllByText("Relay B")).toHaveLength(2);
      // PERF-11: one batched health query per app, never per provider
      await waitFor(() =>
        expect(failoverApiMock.getProvidersHealth).toHaveBeenCalledWith(
          firstApp,
        ),
      );
      expect(failoverApiMock.getProvidersHealth).toHaveBeenCalledTimes(1);
      expect(failoverApiMock.getProviderHealth).not.toHaveBeenCalled();
    });

    it("shows each queued provider's breaker health from the batched query (PERF-11)", async () => {
      setRunning({ ...runningStatus, active_targets: [] });
      failoverApiMock.getFailoverQueue.mockImplementation(
        async (app: string) =>
          app === firstApp
            ? [
                { providerId: "a", providerName: "Relay A" },
                { providerId: "b", providerName: "Relay B" },
              ]
            : [],
      );
      failoverApiMock.getProvidersHealth.mockResolvedValue([
        {
          provider_id: "b",
          app_type: firstApp,
          is_healthy: false,
          consecutive_failures: 5,
          last_success_at: null,
          last_failure_at: null,
          last_error: "boom",
          updated_at: "",
        },
      ]);
      renderPanel();
      const rowB = (await screen.findByText("Relay B")).closest(
        "div.rounded-md",
      ) as HTMLElement;
      const rowA = screen
        .getByText("Relay A")
        .closest("div.rounded-md") as HTMLElement;
      await waitFor(() =>
        expect(within(rowB).getByText("health.circuitOpen")).toBeVisible(),
      );
      expect(within(rowA).queryByText("health.circuitOpen")).toBeNull();
      expect(failoverApiMock.getProviderHealth).not.toHaveBeenCalled();
    });
  });

  describe("listen address / port (stopped, UX-08 auto-save)", () => {
    const address = () =>
      screen.getByLabelText("proxy.settings.fields.listenAddress.label");
    const port = () =>
      screen.getByLabelText("proxy.settings.fields.listenPort.label");

    async function ready() {
      const view = renderPanel();
      await waitFor(() => expect(port()).toHaveValue(15800));
      return view;
    }

    it("has no Save button", async () => {
      await ready();
      expect(screen.queryByRole("button", { name: "common.save" })).toBe(null);
    });

    it("commits a valid loopback address and port on blur, not while typing", async () => {
      await ready();
      fireEvent.change(address(), { target: { value: "localhost" } });
      fireEvent.change(port(), { target: { value: "18080" } });
      // a new port means a new listener: nothing is saved mid-typing
      expect(proxyApiMock.updateGlobalProxyConfig).not.toHaveBeenCalled();
      fireEvent.blur(port());
      await waitFor(() =>
        expect(proxyApiMock.updateGlobalProxyConfig).toHaveBeenCalledWith({
          ...baseConfig,
          listenAddress: "127.0.0.1",
          listenPort: 18080,
        }),
      );
      await waitFor(() =>
        expect(screen.getByRole("status")).toHaveTextContent(
          "common.autoSave.saved",
        ),
      );
      expect(toastMock.success).not.toHaveBeenCalled();
    });

    it("commits on Enter", async () => {
      await ready();
      fireEvent.change(address(), { target: { value: "::1" } });
      fireEvent.keyDown(address(), { key: "Enter" });
      await waitFor(() =>
        expect(proxyApiMock.updateGlobalProxyConfig).toHaveBeenCalledWith(
          expect.objectContaining({ listenAddress: "::1" }),
        ),
      );
    });

    it("does not save on blur when nothing changed", async () => {
      await ready();
      fireEvent.blur(address());
      fireEvent.blur(port());
      await Promise.resolve();
      expect(proxyApiMock.updateGlobalProxyConfig).not.toHaveBeenCalled();
    });

    it.each(["300.1.1.1", "not-an-ip", "1.2.3"])(
      "marks the invalid address %s and does not save it",
      async (value) => {
        await ready();
        fireEvent.change(address(), { target: { value } });
        expect(address()).toHaveAttribute("aria-invalid", "true");
        expect(screen.getByText("proxy.settings.invalidAddress")).toBeVisible();
        fireEvent.blur(address());
        await Promise.resolve();
        expect(proxyApiMock.updateGlobalProxyConfig).not.toHaveBeenCalled();
      },
    );

    it.each(["", "80", "70000"])(
      "marks the invalid port '%s' and does not save it",
      async (value) => {
        await ready();
        fireEvent.change(port(), { target: { value } });
        expect(port()).toHaveAttribute("aria-invalid", "true");
        expect(screen.getByText("proxy.settings.invalidPort")).toBeVisible();
        fireEvent.blur(port());
        await Promise.resolve();
        expect(proxyApiMock.updateGlobalProxyConfig).not.toHaveBeenCalled();
      },
    );

    it("asks before exposing the proxy beyond this machine (SEC-03)", async () => {
      await ready();
      fireEvent.change(address(), { target: { value: "0.0.0.0" } });
      fireEvent.blur(address());

      const dialog = await screen.findByRole("dialog");
      expect(
        within(dialog).getByText("proxy.settings.exposeConfirm.title"),
      ).toBeInTheDocument();
      expect(proxyApiMock.updateGlobalProxyConfig).not.toHaveBeenCalled();

      fireEvent.click(
        within(dialog).getByRole("button", {
          name: "proxy.settings.exposeConfirm.confirm",
        }),
      );
      await waitFor(() =>
        expect(proxyApiMock.updateGlobalProxyConfig).toHaveBeenCalledWith(
          expect.objectContaining({ listenAddress: "0.0.0.0" }),
        ),
      );
    });

    it("cancelling the exposure saves nothing and restores the field", async () => {
      await ready();
      fireEvent.change(address(), { target: { value: "192.168.1.5" } });
      fireEvent.blur(address());
      const dialog = await screen.findByRole("dialog");
      fireEvent.click(
        within(dialog).getByRole("button", { name: "common.cancel" }),
      );
      await waitFor(() =>
        expect(
          screen.queryByText("proxy.settings.exposeConfirm.title"),
        ).not.toBeInTheDocument(),
      );
      expect(proxyApiMock.updateGlobalProxyConfig).not.toHaveBeenCalled();
      expect(address()).toHaveValue("127.0.0.1");
    });

    it("does not re-confirm when the proxy is already exposed", async () => {
      proxyApiMock.getGlobalProxyConfig.mockResolvedValue({
        ...baseConfig,
        listenAddress: "0.0.0.0",
      });
      renderPanel();
      await waitFor(() => expect(port()).toHaveValue(15800));
      expect(address()).toHaveValue("0.0.0.0");
      fireEvent.change(address(), { target: { value: "10.0.0.2" } });
      fireEvent.blur(address());
      await waitFor(() =>
        expect(proxyApiMock.updateGlobalProxyConfig).toHaveBeenCalledWith(
          expect.objectContaining({ listenAddress: "10.0.0.2" }),
        ),
      );
    });

    it("flushes a valid edit on unmount, but never exposes silently", async () => {
      const first = await ready();
      void first;
      fireEvent.change(port(), { target: { value: "16000" } });
      cleanup();
      await waitFor(() =>
        expect(proxyApiMock.updateGlobalProxyConfig).toHaveBeenCalledWith(
          expect.objectContaining({ listenPort: 16000 }),
        ),
      );

      proxyApiMock.updateGlobalProxyConfig.mockClear();
      await ready();
      fireEvent.change(address(), { target: { value: "0.0.0.0" } });
      cleanup();
      await Promise.resolve();
      expect(proxyApiMock.updateGlobalProxyConfig).not.toHaveBeenCalled();
    });

    it("shows a failed save inline", async () => {
      proxyApiMock.updateGlobalProxyConfig.mockRejectedValue(new Error("busy"));
      await ready();
      fireEvent.change(port(), { target: { value: "18081" } });
      fireEvent.blur(port());
      await waitFor(() =>
        expect(screen.getByRole("status")).toHaveTextContent(
          "common.autoSave.failed",
        ),
      );
    });
  });
});

describe("isLoopbackAddress", () => {
  it.each([
    ["127.0.0.1", true],
    ["127.10.0.3", true],
    ["localhost", true],
    ["[::1]", true],
    [" LOCALHOST ", true],
    ["0.0.0.0", false],
    ["192.168.0.1", false],
    ["::", false],
  ])("%s -> %s", (address, expected) => {
    expect(isLoopbackAddress(address)).toBe(expected);
  });
});
