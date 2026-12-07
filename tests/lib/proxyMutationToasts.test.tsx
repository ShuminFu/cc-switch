import type { ReactNode } from "react";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useUpdateAppProxyConfig,
  useUpdateGlobalProxyConfig,
} from "@/lib/query/proxy";
import { useScanProxies, useTestProxy } from "@/hooks/useGlobalProxy";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import { ProxyPanel } from "@/components/proxy/ProxyPanel";
import type { AppProxyConfig, GlobalProxyConfig } from "@/types/proxy";
import { createTestQueryClient } from "../utils/testQueryClient";

const invokeMock = vi.fn();
const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

// Appends interpolation values to the key so tests can see what reached the toast.
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: unknown) => {
      if (!options || typeof options !== "object") return key;
      const values = Object.entries(options)
        .filter(
          ([name, value]) =>
            name !== "defaultValue" &&
            (typeof value === "string" || typeof value === "number"),
        )
        .map(([, value]) => String(value));
      return values.length > 0 ? `${key}: ${values.join(", ")}` : key;
    },
  }),
}));

const GLOBAL_CONFIG: GlobalProxyConfig = {
  proxyEnabled: true,
  listenAddress: "127.0.0.1",
  listenPort: 15721,
  enableLogging: true,
};

const APP_CONFIG: AppProxyConfig = {
  appType: "claude",
  enabled: true,
  autoFailoverEnabled: false,
  maxRetries: 3,
  streamingFirstByteTimeout: 60,
  streamingIdleTimeout: 120,
  nonStreamingTimeout: 600,
  circuitFailureThreshold: 5,
  circuitSuccessThreshold: 2,
  circuitTimeoutSeconds: 60,
  circuitErrorRateThreshold: 0.5,
  circuitMinRequests: 10,
};

function createWrapper() {
  const queryClient = createTestQueryClient();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, invalidateSpy };
}

const toastArgsContain = (mock: typeof toastErrorMock, text: string) =>
  mock.mock.calls.some((call) => JSON.stringify(call).includes(text));

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockResolvedValue(null);
});

// Tauri commands reject with a plain string, so `error.message` was empty and
// every failure showed a reason-less toast next to the caller's own toast.
describe("proxy config mutations leave feedback to their callers", () => {
  it("useUpdateGlobalProxyConfig does not toast on failure", async () => {
    invokeMock.mockRejectedValue("boom");
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useUpdateGlobalProxyConfig(), {
      wrapper,
    });

    await act(async () => {
      await expect(result.current.mutateAsync(GLOBAL_CONFIG)).rejects.toBe(
        "boom",
      );
    });

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("useUpdateGlobalProxyConfig invalidates without toasting on success", async () => {
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useUpdateGlobalProxyConfig(), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync(GLOBAL_CONFIG);
    });

    expect(invokeMock).toHaveBeenCalledWith("update_global_proxy_config", {
      config: GLOBAL_CONFIG,
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["globalProxyConfig"],
    });
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["proxyStatus"] });
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("useUpdateAppProxyConfig does not toast on failure", async () => {
    invokeMock.mockRejectedValue("boom");
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useUpdateAppProxyConfig(), {
      wrapper,
    });

    await act(async () => {
      await expect(result.current.mutateAsync(APP_CONFIG)).rejects.toBe("boom");
    });

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("useUpdateAppProxyConfig invalidates without toasting on success", async () => {
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useUpdateAppProxyConfig(), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync(APP_CONFIG);
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["appProxyConfig", "claude"],
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["autoFailoverEnabled", "claude"],
    });
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["proxyStatus"] });
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });
});

describe("AutoFailoverConfigPanel save feedback", () => {
  it("shows one error toast with the backend reason, then one success toast", async () => {
    let updateFails = true;
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_config_for_app") {
        return Promise.resolve(APP_CONFIG);
      }
      if (command === "update_proxy_config_for_app" && updateFails) {
        return Promise.reject("boom");
      }
      return Promise.resolve(null);
    });
    const { wrapper } = createWrapper();
    render(<AutoFailoverConfigPanel appType="claude" />, { wrapper });

    const saveButton = await screen.findByRole("button", {
      name: "common.save",
    });
    fireEvent.click(saveButton);

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(toastArgsContain(toastErrorMock, "boom")).toBe(true);
    expect(toastSuccessMock).not.toHaveBeenCalled();

    updateFails = false;
    await waitFor(() => expect(saveButton).toBeEnabled());
    fireEvent.click(saveButton);

    await waitFor(() => expect(toastSuccessMock).toHaveBeenCalledTimes(1));
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
  });
});

describe("ProxyPanel listen-address save feedback", () => {
  it("shows one error toast with the backend reason, then one success toast", async () => {
    let updateFails = true;
    invokeMock.mockImplementation((command: string) => {
      switch (command) {
        case "get_proxy_status":
          return Promise.resolve({ running: false, address: "", port: 0 });
        case "get_proxy_takeover_status":
          return Promise.resolve({});
        case "get_global_proxy_config":
          return Promise.resolve(GLOBAL_CONFIG);
        case "get_failover_queue":
          return Promise.resolve([]);
        case "update_global_proxy_config":
          return updateFails ? Promise.reject("boom") : Promise.resolve(null);
        default:
          return Promise.resolve(null);
      }
    });
    const { wrapper } = createWrapper();
    render(
      <ProxyPanel
        enableLocalProxy
        onEnableLocalProxyChange={() => {}}
        onToggleProxy={async () => {}}
        isProxyPending={false}
      />,
      { wrapper },
    );

    const saveButton = await screen.findByRole("button", {
      name: "common.save",
    });
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("get_global_proxy_config"),
    );
    await waitFor(() =>
      expect(screen.getByLabelText(/listenPort/)).toHaveValue(15721),
    );
    fireEvent.click(saveButton);

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(toastArgsContain(toastErrorMock, "boom")).toBe(true);
    expect(toastSuccessMock).not.toHaveBeenCalled();

    updateFails = false;
    await waitFor(() => expect(saveButton).toBeEnabled());
    fireEvent.click(saveButton);

    await waitFor(() => expect(toastSuccessMock).toHaveBeenCalledTimes(1));
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
  });
});

describe("global outbound proxy hooks report the backend reason", () => {
  it("useTestProxy shows the rejected string", async () => {
    invokeMock.mockRejectedValue("proxy refused the connection");
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useTestProxy(), { wrapper });

    await act(async () => {
      await expect(
        result.current.mutateAsync("http://127.0.0.1:7890"),
      ).rejects.toBe("proxy refused the connection");
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(
      toastArgsContain(toastErrorMock, "proxy refused the connection"),
    ).toBe(true);
  });

  it("useScanProxies shows the rejected string", async () => {
    invokeMock.mockRejectedValue("scan not supported");
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useScanProxies(), { wrapper });

    await act(async () => {
      await expect(result.current.mutateAsync()).rejects.toBe(
        "scan not supported",
      );
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastArgsContain(toastErrorMock, "scan not supported")).toBe(true);
  });
});
