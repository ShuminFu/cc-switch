import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProxyPanel } from "@/components/proxy/ProxyPanel";
import { mockInvoke } from "../msw/invokeRecorder";
import { createTestQueryClient } from "../utils/testQueryClient";

// CCS-088 / F3-10: listen address / port validation in ProxyPanel, against
// the real proxy query hooks and MSW.

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

const INVALID_ADDRESS =
  "Invalid address. Enter an IPv4 (e.g. 127.0.0.1), IPv6 (e.g. ::1), or localhost";
const INVALID_PORT = "Invalid port, please enter a number between 1024-65535";

// A port that differs from the component's initial state, so the tests can
// wait until the stored config has loaded before editing the fields.
const STORED_CONFIG = {
  proxyEnabled: false,
  listenAddress: "127.0.0.1",
  listenPort: 15999,
  enableLogging: true,
  accessToken: "ccsp-test-token",
  requireLocalToken: false,
};

function renderPanel() {
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <ProxyPanel
        enableLocalProxy
        onEnableLocalProxyChange={() => undefined}
        onToggleProxy={async () => undefined}
        isProxyPending={false}
      />
    </QueryClientProvider>,
  );
}

async function fill(address: string, port: string) {
  await waitFor(() =>
    expect(screen.getByLabelText("Listen Port")).toHaveValue(15999),
  );
  fireEvent.change(screen.getByLabelText("Listen Address"), {
    target: { value: address },
  });
  fireEvent.change(screen.getByLabelText("Listen Port"), {
    target: { value: port },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
}

describe("ProxyPanel listen address and port", () => {
  beforeEach(() => {
    toastMocks.success.mockReset();
    toastMocks.error.mockReset();
  });

  it.each(["300.1.1.1", "abc", "", "1.2.3", "[::1]"])(
    "rejects the address %j without saving",
    async (address) => {
      const { callsTo } = mockInvoke({
        get_global_proxy_config: STORED_CONFIG,
        update_global_proxy_config: null,
      });
      renderPanel();
      await fill(address, "15721");
      expect(toastMocks.error).toHaveBeenCalledWith(INVALID_ADDRESS);
      expect(callsTo("update_global_proxy_config")).toHaveLength(0);
    },
  );

  it.each(["80", "1023", "65536", "1e4", ""])(
    "rejects the port %j without saving",
    async (port) => {
      const { callsTo } = mockInvoke({
        get_global_proxy_config: STORED_CONFIG,
        update_global_proxy_config: null,
      });
      renderPanel();
      await fill("127.0.0.1", port);
      expect(toastMocks.error).toHaveBeenCalledWith(INVALID_PORT);
      expect(callsTo("update_global_proxy_config")).toHaveLength(0);
    },
  );

  it.each([
    ["localhost", "127.0.0.1"],
    [" ::1 ", "::1"],
    ["::", "::"],
    ["192.168.1.20", "192.168.1.20"],
  ])("saves %j as %j", async (address, saved) => {
    const { callsTo } = mockInvoke({
      get_global_proxy_config: STORED_CONFIG,
      update_global_proxy_config: null,
    });
    renderPanel();
    await fill(address, "1024");
    await waitFor(() =>
      expect(callsTo("update_global_proxy_config")).toHaveLength(1),
    );
    expect(callsTo("update_global_proxy_config")[0].args.config).toMatchObject({
      listenAddress: saved,
      listenPort: 1024,
    });
    expect(toastMocks.error).not.toHaveBeenCalled();
  });

  it("warns about LAN exposure for a non-loopback address", async () => {
    mockInvoke({
      get_global_proxy_config: STORED_CONFIG,
      update_global_proxy_config: null,
    });
    renderPanel();
    await fill("0.0.0.0", "15721");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This address exposes the proxy to other devices",
    );
  });

  it("locks the fields while the proxy is running", async () => {
    mockInvoke({
      get_proxy_overview: {
        status: {
          running: true,
          address: "127.0.0.1",
          port: 15721,
          active_connections: 0,
          total_requests: 0,
          success_requests: 0,
          failed_requests: 0,
          success_rate: 0,
          uptime_seconds: 5,
          current_provider: null,
          current_provider_id: null,
          last_request_at: null,
          last_error: null,
          failover_count: 0,
          active_targets: [],
        },
        takeover: {
          claude: false,
          codex: false,
          gemini: false,
          grokbuild: false,
          opencode: false,
          openclaw: false,
          hermes: false,
        },
      },
    });
    renderPanel();
    await waitFor(() =>
      expect(screen.getByLabelText("Listen Address")).toBeDisabled(),
    );
    expect(screen.getByLabelText("Listen Port")).toBeDisabled();
    expect(
      screen.getAllByText(
        "Restart routing service for address or port changes to take effect",
      ).length,
    ).toBeGreaterThan(0);
  });
});
