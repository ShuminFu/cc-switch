import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProxyPanel } from "@/components/proxy/ProxyPanel";
import type { GlobalProxyConfig, ProxyStatus } from "@/types/proxy";

const toastSuccess = vi.fn();
const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

const proxyState: { isRunning: boolean; status: ProxyStatus | undefined } = {
  isRunning: false,
  status: undefined,
};
vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({
    status: proxyState.status,
    isRunning: proxyState.isRunning,
  }),
}));

vi.mock("@/lib/query/failover", () => ({
  useFailoverQueue: () => ({ data: [] }),
  useProviderHealth: () => ({ data: undefined }),
}));

const globalConfigState: { value: GlobalProxyConfig } = {
  value: {
    proxyEnabled: false,
    listenAddress: "127.0.0.1",
    listenPort: 15721,
    enableLogging: true,
  },
};
const mutateAsync = vi.fn<(config: GlobalProxyConfig) => Promise<void>>();

vi.mock("@/lib/query/proxy", () => ({
  useProxyTakeoverStatus: () => ({ data: undefined }),
  useSetProxyTakeoverForApp: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useGlobalProxyConfig: () => ({ data: globalConfigState.value }),
  useUpdateGlobalProxyConfig: () => ({ mutateAsync, isPending: false }),
}));

const renderPanel = () =>
  render(
    <ProxyPanel
      enableLocalProxy
      onEnableLocalProxyChange={vi.fn()}
      onToggleProxy={vi.fn(async () => {})}
      isProxyPending={false}
    />,
  );

const runningStatus: ProxyStatus = {
  running: true,
  address: "0.0.0.0",
  port: 15721,
  active_connections: 0,
  total_requests: 0,
  success_requests: 0,
  failed_requests: 0,
  success_rate: 100,
  uptime_seconds: 5,
  current_provider: null,
  current_provider_id: null,
  last_request_at: null,
  last_error: null,
  failover_count: 0,
  active_targets: [],
};

// The test i18n instance has no resources, so labels fall back to their
// (Chinese) defaultValue.
const ADDRESS_LABEL = "监听地址";
const PORT_LABEL = "监听端口";

const typeAddress = (value: string) => {
  const input = screen.getByLabelText(ADDRESS_LABEL);
  fireEvent.change(input, { target: { value } });
};

const clickSave = () =>
  fireEvent.click(screen.getByRole("button", { name: "保存" }));

const confirmTitle = "proxy.settings.exposeWarningTitle";
const bannerText = "proxy.settings.exposeWarningBanner";

describe("ProxyPanel listen address exposure", () => {
  beforeEach(() => {
    proxyState.isRunning = false;
    proxyState.status = undefined;
    globalConfigState.value = {
      proxyEnabled: false,
      listenAddress: "127.0.0.1",
      listenPort: 15721,
      enableLogging: true,
    };
    mutateAsync.mockResolvedValue(undefined);
  });

  it("asks before saving 0.0.0.0", async () => {
    renderPanel();
    typeAddress("0.0.0.0");
    clickSave();

    expect(
      await screen.findByRole("dialog", { name: confirmTitle }),
    ).toBeInTheDocument();
    expect(mutateAsync).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", {
        name: "proxy.settings.exposeWarningConfirm",
      }),
    );
    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    expect(mutateAsync).toHaveBeenCalledWith(
      expect.objectContaining({ listenAddress: "0.0.0.0", listenPort: 15721 }),
    );
  });

  it("asks before saving a LAN address", async () => {
    renderPanel();
    typeAddress("192.168.1.10");
    clickSave();

    expect(
      await screen.findByRole("dialog", { name: confirmTitle }),
    ).toBeInTheDocument();
    expect(mutateAsync).not.toHaveBeenCalled();
  });

  it("cancel performs no mutation", async () => {
    renderPanel();
    typeAddress("0.0.0.0");
    clickSave();

    await screen.findByRole("dialog", { name: confirmTitle });
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: confirmTitle })).toBeNull(),
    );
    expect(mutateAsync).not.toHaveBeenCalled();
  });

  it.each([
    ["127.0.0.1", "127.0.0.1"],
    ["localhost", "127.0.0.1"],
    ["::1", "::1"],
  ])("saves loopback %s directly", async (input, saved) => {
    renderPanel();
    typeAddress(input);
    clickSave();

    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    expect(mutateAsync).toHaveBeenCalledWith(
      expect.objectContaining({ listenAddress: saved }),
    );
    expect(screen.queryByRole("dialog", { name: confirmTitle })).toBeNull();
  });

  it("does not ask again when the exposed address is unchanged", async () => {
    globalConfigState.value = {
      ...globalConfigState.value,
      listenAddress: "0.0.0.0",
    };
    renderPanel();
    fireEvent.change(screen.getByLabelText(PORT_LABEL), {
      target: { value: "15800" },
    });
    clickSave();

    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    expect(mutateAsync).toHaveBeenCalledWith(
      expect.objectContaining({ listenAddress: "0.0.0.0", listenPort: 15800 }),
    );
  });

  it("invalid input still shows the invalid-address toast", () => {
    renderPanel();
    typeAddress("256.1.1.1");
    clickSave();

    expect(toastError).toHaveBeenCalledTimes(1);
    expect(toastError).toHaveBeenCalledWith(
      expect.stringContaining("localhost"),
    );
    expect(mutateAsync).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog", { name: confirmTitle })).toBeNull();
  });

  it("shows no exposure warning for a loopback address", () => {
    renderPanel();
    expect(screen.queryByText(bannerText)).toBeNull();
  });

  it("shows the exposure warning while stopped", () => {
    globalConfigState.value = {
      ...globalConfigState.value,
      listenAddress: "192.168.1.10",
    };
    renderPanel();
    expect(screen.getByRole("alert")).toHaveTextContent(bannerText);
  });

  it("shows the exposure warning while running", () => {
    globalConfigState.value = {
      ...globalConfigState.value,
      listenAddress: "0.0.0.0",
    };
    proxyState.isRunning = true;
    proxyState.status = runningStatus;
    renderPanel();

    // The address fields are hidden while running, the warning is not.
    expect(screen.queryByLabelText(ADDRESS_LABEL)).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent(bannerText);
  });
});
