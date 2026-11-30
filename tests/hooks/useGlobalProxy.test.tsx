import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useGlobalProxyUrl,
  useScanProxies,
  useSetGlobalProxyUrl,
  useTestProxy,
  useUpstreamProxyStatus,
} from "@/hooks/useGlobalProxy";
import { createQueryWrapper } from "../utils/queryWrapper";

const api = vi.hoisted(() => ({
  getGlobalProxyUrl: vi.fn(),
  setGlobalProxyUrl: vi.fn(),
  testProxyUrl: vi.fn(),
  getUpstreamProxyStatus: vi.fn(),
  scanLocalProxies: vi.fn(),
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@/lib/api/globalProxy", () => api);

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key}:${JSON.stringify(opts)}` : key,
  }),
}));

describe("useGlobalProxy hooks", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
  });

  it("reads the proxy URL and upstream status", async () => {
    api.getGlobalProxyUrl.mockResolvedValue("http://127.0.0.1:7890");
    api.getUpstreamProxyStatus.mockResolvedValue({
      enabled: true,
      proxyUrl: "http://127.0.0.1:7890",
    });
    const { wrapper } = createQueryWrapper();

    const url = renderHook(() => useGlobalProxyUrl(), { wrapper });
    const status = renderHook(() => useUpstreamProxyStatus(), { wrapper });

    await waitFor(() =>
      expect(url.result.current.data).toBe("http://127.0.0.1:7890"),
    );
    await waitFor(() =>
      expect(status.result.current.data).toMatchObject({ enabled: true }),
    );
  });

  it("saves the URL, invalidates caches and reports failures", async () => {
    api.setGlobalProxyUrl.mockResolvedValueOnce(undefined);
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const { result } = renderHook(() => useSetGlobalProxyUrl(), { wrapper });

    await act(() => result.current.mutateAsync("socks5://localhost:1080"));
    expect(api.setGlobalProxyUrl.mock.calls[0][0]).toBe(
      "socks5://localhost:1080",
    );
    expect(toastSuccess).toHaveBeenCalledWith("settings.globalProxy.saved");
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["globalProxyUrl"] });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ["upstreamProxyStatus"],
    });

    api.setGlobalProxyUrl.mockRejectedValueOnce("invalid url");
    await act(async () => {
      await expect(result.current.mutateAsync("bad")).rejects.toBe(
        "invalid url",
      );
    });
    expect(toastError).toHaveBeenCalledWith(
      'settings.globalProxy.saveFailed:{"error":"invalid url"}',
    );
  });

  it("toasts the outcome of a proxy test", async () => {
    const { wrapper } = createQueryWrapper();
    const { result } = renderHook(() => useTestProxy(), { wrapper });

    api.testProxyUrl.mockResolvedValueOnce({ success: true, latencyMs: 12 });
    await act(() => result.current.mutateAsync("http://p"));
    expect(toastSuccess).toHaveBeenCalledWith(
      'settings.globalProxy.testSuccess:{"latency":12}',
    );

    api.testProxyUrl.mockResolvedValueOnce({
      success: false,
      latencyMs: 0,
      error: "timeout",
    });
    await act(() => result.current.mutateAsync("http://p"));
    expect(toastError).toHaveBeenCalledWith(
      'settings.globalProxy.testFailed:{"error":"timeout"}',
    );
  });

  it("returns detected proxies and toasts scan errors", async () => {
    const { wrapper } = createQueryWrapper();
    const { result } = renderHook(() => useScanProxies(), { wrapper });

    api.scanLocalProxies.mockResolvedValueOnce([
      { url: "http://127.0.0.1:7890", proxyType: "http", port: 7890 },
    ]);
    const found = await act(() => result.current.mutateAsync());
    expect(found).toHaveLength(1);

    api.scanLocalProxies.mockRejectedValueOnce(new Error("scan broke"));
    await act(async () => {
      await expect(result.current.mutateAsync()).rejects.toThrow();
    });
    expect(toastError).toHaveBeenCalledWith(
      'settings.globalProxy.scanFailed:{"error":"scan broke"}',
    );
  });
});
