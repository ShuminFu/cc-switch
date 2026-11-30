import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProxyPanel } from "@/components/proxy/ProxyPanel";
import type { ProxyStatus } from "@/types/proxy";
import { createTestQueryClient } from "../utils/testQueryClient";

const proxyState = vi.hoisted(() => ({
  status: undefined as ProxyStatus | undefined,
  isRunning: false,
}));
const proxyApi = vi.hoisted(() => ({
  getProxyTakeoverStatus: vi.fn(),
  setProxyTakeoverForApp: vi.fn(),
  getGlobalProxyConfig: vi.fn(),
  updateGlobalProxyConfig: vi.fn(),
  getRemoteAccessToken: vi.fn(),
}));
const failoverApi = vi.hoisted(() => ({
  getFailoverQueue: vi.fn(),
  getProviderHealth: vi.fn(),
}));
// framer-motion calls window.scrollTo, which jsdom does not implement.
window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;

const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => proxyState,
}));
vi.mock("@/lib/api/proxy", () => ({ proxyApi }));
vi.mock("@/lib/api/failover", () => ({ failoverApi }));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts?.app ? `${key}|${String(opts.app)}` : key,
  }),
}));

const globalConfig = {
  proxyEnabled: true,
  listenAddress: "127.0.0.1",
  listenPort: 15800,
  enableLogging: true,
};

const runningStatus = {
  running: true,
  address: "127.0.0.1",
  port: 15721,
  active_connections: 3,
  total_requests: 120,
  success_requests: 118,
  failed_requests: 2,
  success_rate: 98.3,
  uptime_seconds: 3725,
  current_provider: null,
  current_provider_id: null,
  last_request_at: null,
  last_error: null,
  failover_count: 0,
  active_targets: [
    { app_type: "claude", provider_id: "p1", provider_name: "Relay One" },
  ],
} as unknown as ProxyStatus;

function renderPanel(
  overrides: Partial<Parameters<typeof ProxyPanel>[0]> = {},
) {
  const props = {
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

describe("ProxyPanel", () => {
  beforeEach(() => {
    Object.values(proxyApi).forEach((fn) => fn.mockReset());
    Object.values(failoverApi).forEach((fn) => fn.mockReset());
    proxyApi.getGlobalProxyConfig.mockResolvedValue(globalConfig);
    proxyApi.updateGlobalProxyConfig.mockResolvedValue(undefined);
    proxyApi.getProxyTakeoverStatus.mockResolvedValue({
      claude: true,
      codex: false,
      gemini: false,
      grokbuild: false,
    });
    proxyApi.setProxyTakeoverForApp.mockResolvedValue(undefined);
    proxyApi.getRemoteAccessToken.mockResolvedValue("tok");
    failoverApi.getFailoverQueue.mockResolvedValue([]);
    failoverApi.getProviderHealth.mockResolvedValue(null);
    proxyState.status = undefined;
    proxyState.isRunning = false;
  });

  describe("when the proxy is stopped", () => {
    it("forwards the feature and service toggles", async () => {
      const user = userEvent.setup();
      const props = renderPanel();
      expect(
        screen.getByText("settings.advanced.proxy.stopped"),
      ).toBeInTheDocument();

      await user.click(
        screen.getByRole("switch", {
          name: "settings.advanced.proxy.enableFeature",
        }),
      );
      expect(props.onEnableLocalProxyChange).toHaveBeenCalledWith(false);

      const [, serviceSwitch] = screen.getAllByRole("switch");
      await user.click(serviceSwitch);
      expect(props.onToggleProxy).toHaveBeenCalledWith(true);
    });

    it("saves a valid listen address and port", async () => {
      const user = userEvent.setup();
      renderPanel();
      const port = screen.getByLabelText(
        "proxy.settings.fields.listenPort.label",
      );
      await waitFor(() => expect(port).toHaveValue(15800));

      const address = screen.getByLabelText(
        "proxy.settings.fields.listenAddress.label",
      );
      await user.clear(address);
      await user.type(address, "localhost");
      await user.clear(port);
      await user.type(port, "18080");
      await user.click(screen.getByRole("button", { name: "common.save" }));

      await waitFor(() =>
        expect(proxyApi.updateGlobalProxyConfig).toHaveBeenCalledWith({
          ...globalConfig,
          listenAddress: "127.0.0.1",
          listenPort: 18080,
        }),
      );
      expect(toastSuccess).toHaveBeenCalledWith("proxy.settings.configSaved", {
        closeButton: true,
      });
    });

    it.each([
      ["999.1.1.1", "15721", "proxy.settings.invalidAddress"],
      ["127.0.0.1", "80", "proxy.settings.invalidPort"],
      ["127.0.0.1", "", "proxy.settings.invalidPort"],
    ])(
      "rejects address %s / port %s",
      async (addressValue, portValue, error) => {
        const user = userEvent.setup();
        renderPanel();
        const port = screen.getByLabelText(
          "proxy.settings.fields.listenPort.label",
        );
        await waitFor(() => expect(port).toHaveValue(15800));
        const address = screen.getByLabelText(
          "proxy.settings.fields.listenAddress.label",
        );

        await user.clear(address);
        await user.type(address, addressValue);
        await user.clear(port);
        if (portValue) await user.type(port, portValue);
        await user.click(screen.getByRole("button", { name: "common.save" }));

        expect(toastError).toHaveBeenCalledWith(error);
        expect(proxyApi.updateGlobalProxyConfig).not.toHaveBeenCalled();
      },
    );
  });

  describe("when the proxy is running", () => {
    beforeEach(() => {
      proxyState.isRunning = true;
      proxyState.status = runningStatus;
    });

    it("shows the service address, active targets and stats", async () => {
      renderPanel();
      expect(screen.getByText("http://127.0.0.1:15721")).toBeInTheDocument();
      expect(screen.getByText("Relay One")).toBeInTheDocument();
      expect(screen.getByText("98.3%")).toBeInTheDocument();
      expect(screen.getByText("120")).toBeInTheDocument();
      expect(
        screen.queryByLabelText("proxy.settings.fields.listenPort.label"),
      ).not.toBeInTheDocument();
    });

    it("toggles takeover for an app", async () => {
      const user = userEvent.setup();
      renderPanel();
      // feature, service, claude, codex, gemini, grokbuild, logging
      await waitFor(() =>
        expect(screen.getAllByRole("switch")[2]).toBeChecked(),
      );
      const codexSwitch = screen.getAllByRole("switch")[3];
      expect(codexSwitch).not.toBeChecked();

      await user.click(codexSwitch);

      await waitFor(() =>
        expect(proxyApi.setProxyTakeoverForApp).toHaveBeenCalledWith(
          "codex",
          true,
        ),
      );
      await waitFor(() =>
        expect(toastSuccess).toHaveBeenCalledWith(
          "proxy.takeover.enabled|codex",
          { closeButton: true },
        ),
      );
    });

    it("reports a failed takeover change", async () => {
      proxyApi.setProxyTakeoverForApp.mockRejectedValue(new Error("busy"));
      const user = userEvent.setup();
      renderPanel();
      await user.click(screen.getAllByRole("switch")[4]);
      await waitFor(() =>
        expect(toastError).toHaveBeenCalledWith("proxy.takeover.failed"),
      );
    });

    it("turns request logging off", async () => {
      const user = userEvent.setup();
      renderPanel();
      const switches = screen.getAllByRole("switch");
      const logging = switches[switches.length - 1];
      await waitFor(() => expect(logging).toBeChecked());

      await user.click(logging);

      await waitFor(() =>
        expect(proxyApi.updateGlobalProxyConfig).toHaveBeenCalledWith({
          ...globalConfig,
          enableLogging: false,
        }),
      );
      expect(toastSuccess).toHaveBeenCalledWith("proxy.logging.disabled", {
        closeButton: true,
      });
    });

    it("lists failover queues per app", async () => {
      failoverApi.getFailoverQueue.mockImplementation(async (app: string) =>
        app === "codex"
          ? [{ providerId: "c1", providerName: "Codex Primary" }]
          : [],
      );
      renderPanel();
      expect(await screen.findByText("Codex Primary")).toBeInTheDocument();
      expect(screen.getByText("proxy.failoverQueue.title")).toBeInTheDocument();
    });
  });
});
