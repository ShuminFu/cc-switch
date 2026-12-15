import {
  render,
  screen,
  fireEvent,
  waitFor,
  within,
} from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import { ProxyPanel } from "@/components/proxy/ProxyPanel";
import { isLoopbackListenAddress } from "@/components/proxy/listenAddress";
import type { GlobalProxyConfig, ProxyStatus } from "@/types/proxy";

// framer-motion measures layout via window.scrollTo, which jsdom does not implement.
window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const toastSuccess = vi.fn();
const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

const mutateAsync = vi.fn();
let globalConfig: GlobalProxyConfig;
let status: ProxyStatus;

vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({ status, isRunning: status.running }),
}));

vi.mock("@/lib/query/proxy", () => ({
  useProxyTakeoverStatus: () => ({ data: undefined }),
  useSetProxyTakeoverForApp: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useGlobalProxyConfig: () => ({ data: globalConfig }),
  useUpdateGlobalProxyConfig: () => ({ mutateAsync, isPending: false }),
}));

const getProxyCallerToken = vi.fn();
const rotateProxyCallerToken = vi.fn();
vi.mock("@/lib/api/proxy", () => ({
  proxyApi: {
    getProxyCallerToken: () => getProxyCallerToken(),
    rotateProxyCallerToken: () => rotateProxyCallerToken(),
  },
}));

const copyTextMock = vi.fn();
vi.mock("@/lib/clipboard", () => ({
  copyText: (text: string) => copyTextMock(text),
}));

vi.mock("@/lib/query/failover", () => ({
  useFailoverQueue: () => ({ data: [] }),
  useFailoverQueues: (appTypes: readonly string[]) =>
    appTypes.map(() => ({ data: [] })),
  useProviderHealth: () => ({ data: undefined }),
}));

function baseStatus(overrides: Partial<ProxyStatus> = {}): ProxyStatus {
  return {
    running: false,
    address: "127.0.0.1",
    port: 15721,
    active_connections: 0,
    total_requests: 0,
    success_requests: 0,
    failed_requests: 0,
    success_rate: 100,
    uptime_seconds: 0,
    current_provider: null,
    current_provider_id: null,
    last_request_at: null,
    last_error: null,
    failover_count: 0,
    ...overrides,
  };
}

function renderPanel() {
  return render(
    <ProxyPanel
      enableLocalProxy
      onEnableLocalProxyChange={vi.fn()}
      onToggleProxy={vi.fn(async () => {})}
      isProxyPending={false}
    />,
  );
}

function saveAddress(address: string) {
  fireEvent.change(
    screen.getByLabelText("proxy.settings.fields.listenAddress.label"),
    {
      target: { value: address },
    },
  );
  fireEvent.click(screen.getByRole("button", { name: "common.save" }));
}

describe("isLoopbackListenAddress", () => {
  it("classifies loopback and exposed addresses", () => {
    for (const ok of ["127.0.0.1", "127.1.2.3", "::1", "[::1]", "localhost"]) {
      expect(isLoopbackListenAddress(ok)).toBe(true);
    }
    for (const exposed of ["0.0.0.0", "::", "192.168.1.5", "10.0.0.2"]) {
      expect(isLoopbackListenAddress(exposed)).toBe(false);
    }
  });
});

describe("ProxyPanel caller token", () => {
  const oldToken = "PROXY_MANAGED_0123456789abcdef0123456789abcdef";
  const newToken = "PROXY_MANAGED_fedcba9876543210fedcba9876543210";

  beforeEach(() => {
    toastSuccess.mockReset();
    toastError.mockReset();
    copyTextMock.mockReset();
    copyTextMock.mockResolvedValue(undefined);
    getProxyCallerToken.mockReset();
    getProxyCallerToken.mockResolvedValue(oldToken);
    rotateProxyCallerToken.mockReset();
    rotateProxyCallerToken.mockResolvedValue(newToken);
    globalConfig = {
      proxyEnabled: true,
      listenAddress: "127.0.0.1",
      listenPort: 15721,
      enableLogging: true,
    };
    status = baseStatus({ running: true });
  });

  it("shows a masked token and copies the full value", async () => {
    renderPanel();
    const masked = await screen.findByText("PROXY_MANAGED_0123••••cdef");
    expect(masked).toBeInTheDocument();
    expect(screen.queryByText(oldToken)).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", {
        name: "proxy.settings.fields.callerToken.copy",
      }),
    );
    await waitFor(() => expect(copyTextMock).toHaveBeenCalledWith(oldToken));
    expect(toastSuccess).toHaveBeenCalledTimes(1);
  });

  it("rotates the token only after confirming", async () => {
    renderPanel();
    await screen.findByText("PROXY_MANAGED_0123••••cdef");

    fireEvent.click(
      screen.getByRole("button", {
        name: "proxy.settings.fields.callerToken.rotate",
      }),
    );
    expect(
      await screen.findByText(
        "proxy.settings.fields.callerToken.rotateConfirmTitle",
      ),
    ).toBeInTheDocument();
    expect(rotateProxyCallerToken).not.toHaveBeenCalled();

    const confirmButtons = screen.getAllByRole("button", {
      name: "proxy.settings.fields.callerToken.rotate",
    });
    fireEvent.click(confirmButtons[confirmButtons.length - 1]);
    expect(
      await screen.findByText("PROXY_MANAGED_fedc••••3210"),
    ).toBeInTheDocument();
    expect(rotateProxyCallerToken).toHaveBeenCalledTimes(1);
  });
});

describe("ProxyPanel listen address", () => {
  beforeEach(() => {
    getProxyCallerToken.mockReset();
    getProxyCallerToken.mockResolvedValue("PROXY_MANAGED_0123456789abcdef");
    mutateAsync.mockReset();
    mutateAsync.mockResolvedValue(undefined);
    toastSuccess.mockReset();
    toastError.mockReset();
    globalConfig = {
      proxyEnabled: false,
      listenAddress: "127.0.0.1",
      listenPort: 15721,
      enableLogging: true,
    };
    status = baseStatus();
  });

  it.each(["0.0.0.0", "::", "192.168.1.5"])(
    "asks for confirmation before saving %s and keeps the saved address on cancel",
    async (address) => {
      renderPanel();
      saveAddress(address);

      expect(
        await screen.findByText("proxy.settings.exposedConfirm.title"),
      ).toBeInTheDocument();
      expect(mutateAsync).not.toHaveBeenCalled();

      fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
      await waitFor(() =>
        expect(
          screen.queryByText("proxy.settings.exposedConfirm.title"),
        ).not.toBeInTheDocument(),
      );
      expect(mutateAsync).not.toHaveBeenCalled();
    },
  );

  it("persists an exposed address only after confirming", async () => {
    renderPanel();
    saveAddress("0.0.0.0");

    fireEvent.click(
      await screen.findByRole("button", {
        name: "proxy.settings.exposedConfirm.confirm",
      }),
    );

    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    expect(mutateAsync.mock.calls[0][0]).toMatchObject({
      listenAddress: "0.0.0.0",
      listenPort: 15721,
    });
    await waitFor(() => expect(toastSuccess).toHaveBeenCalledTimes(1));
  });

  it.each(["127.0.0.1", "::1", "localhost"])(
    "saves %s without a confirmation",
    async (address) => {
      renderPanel();
      saveAddress(address);

      await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
      expect(
        screen.queryByText("proxy.settings.exposedConfirm.title"),
      ).not.toBeInTheDocument();
    },
  );
});

describe("ProxyPanel while running", () => {
  beforeEach(() => {
    getProxyCallerToken.mockReset();
    getProxyCallerToken.mockResolvedValue("PROXY_MANAGED_0123456789abcdef");
    mutateAsync.mockReset();
    mutateAsync.mockResolvedValue(undefined);
    toastSuccess.mockReset();
    toastError.mockReset();
    globalConfig = {
      proxyEnabled: true,
      listenAddress: "0.0.0.0",
      listenPort: 15721,
      enableLogging: true,
    };
  });

  it("shows a persistent warning when bound to a non-loopback address", () => {
    status = baseStatus({ running: true, address: "0.0.0.0" });
    renderPanel();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "proxy.panel.exposedWarning",
    );
  });

  it("leads from the warning to the caller token row (CCS-295)", async () => {
    status = baseStatus({ running: true, address: "0.0.0.0" });
    renderPanel();
    const scrollIntoView = vi.fn();
    const row = screen.getByRole("group", {
      name: "proxy.settings.fields.callerToken.label",
    });
    row.scrollIntoView = scrollIntoView;

    fireEvent.click(
      within(screen.getByRole("alert")).getByRole("button", {
        name: "proxy.panel.showCallerToken",
      }),
    );

    expect(document.activeElement).toBe(row);
    expect(scrollIntoView).toHaveBeenCalledTimes(1);
    // The token's own controls are inside the focused row.
    expect(
      within(row).getByRole("button", {
        name: "proxy.settings.fields.callerToken.rotate",
      }),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(
        screen.getByTestId("proxy-caller-token-masked"),
      ).not.toHaveTextContent("…"),
    );
  });

  it("shows no warning on loopback", () => {
    status = baseStatus({ running: true, address: "127.0.0.1" });
    renderPanel();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("toggling logging shows exactly one toast", async () => {
    status = baseStatus({ running: true, address: "127.0.0.1" });
    renderPanel();
    const loggingSwitch = screen
      .getByText("proxy.settings.fields.enableLogging.label")
      .closest("div.flex")
      ?.querySelector("button[role='switch']");
    expect(loggingSwitch).toBeTruthy();
    fireEvent.click(loggingSwitch!);

    await waitFor(() => expect(mutateAsync).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(toastSuccess).toHaveBeenCalledTimes(1));
    expect(toastError).not.toHaveBeenCalled();
  });
});
