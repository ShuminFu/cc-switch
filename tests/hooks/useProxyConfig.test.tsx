import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useProxyConfig } from "@/hooks/useProxyConfig";
import type { ProxyConfig } from "@/types/proxy";
import { createQueryWrapper } from "../utils/queryWrapper";

const invokeMock = vi.fn();
const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts?.error ? `${key}:${String(opts.error)}` : key,
  }),
}));

const config: ProxyConfig = {
  listen_address: "127.0.0.1",
  listen_port: 15721,
  max_retries: 3,
  enable_logging: true,
  live_takeover_active: false,
  streaming_first_byte_timeout: 30,
  streaming_idle_timeout: 60,
  non_streaming_timeout: 120,
};

describe("useProxyConfig", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("loads the config and saves updates", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_proxy_config") return config;
      if (cmd === "update_proxy_config") return null;
      throw new Error(`unexpected ${cmd}`);
    });
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const { result } = renderHook(() => useProxyConfig(), { wrapper });

    await waitFor(() => expect(result.current.config).toEqual(config));

    const next = { ...config, listen_port: 16000 };
    await act(() => result.current.updateConfig(next));

    expect(invokeMock).toHaveBeenCalledWith(
      "update_proxy_config",
      { config: next },
      undefined,
    );
    expect(toastSuccess).toHaveBeenCalledWith("proxy.settings.toast.saved", {
      closeButton: true,
    });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["proxyConfig"] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["proxyStatus"] });
  });

  it("shows an error toast when saving fails", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_proxy_config") return config;
      throw new Error("port in use");
    });
    const { wrapper } = createQueryWrapper();
    const { result } = renderHook(() => useProxyConfig(), { wrapper });
    await waitFor(() => expect(result.current.config).toBeDefined());

    await act(async () => {
      await expect(result.current.updateConfig(config)).rejects.toThrow();
    });

    expect(toastError).toHaveBeenCalledWith(
      "proxy.settings.toast.saveFailed:port in use",
    );
  });
});
