import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { queryKeys } from "@/lib/query/keys";

const api = vi.hoisted(() => ({
  getProxyConfig: vi.fn(),
  updateProxyConfig: vi.fn(),
}));
const toast = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("@/lib/api/proxy", () => ({ proxyApi: api }));
vi.mock("sonner", () => ({ toast }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options?.error ? `${key}:${options.error}` : key,
  }),
}));

import { useProxyConfig } from "@/hooks/useProxyConfig";
import type { ProxyConfig } from "@/types/proxy";

const config = {
  listenAddress: "127.0.0.1",
  listenPort: 15721,
} as unknown as ProxyConfig;

describe("useProxyConfig (INFRA-12)", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    toast.success.mockReset();
    toast.error.mockReset();
    api.getProxyConfig.mockResolvedValue(config);
  });

  function setup() {
    const client = createTestQueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    return { client, ...renderHook(() => useProxyConfig(), { wrapper }) };
  }

  it("loads the config and, on save, toasts and invalidates config + status", async () => {
    const { result, client } = setup();
    await waitFor(() => expect(result.current.config).toEqual(config));
    const invalidate = vi.spyOn(client, "invalidateQueries");
    api.updateProxyConfig.mockResolvedValue(undefined);

    await act(() => result.current.updateConfig(config));
    expect(api.updateProxyConfig).toHaveBeenCalledWith(config);
    expect(toast.success).toHaveBeenCalledWith("proxy.settings.toast.saved", {
      closeButton: true,
    });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: queryKeys.proxyConfig,
    });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: queryKeys.proxyStatus,
    });
  });

  it("toasts the error message when saving fails", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    api.updateProxyConfig.mockRejectedValue(new Error("port in use"));

    await expect(result.current.updateConfig(config)).rejects.toThrow(
      "port in use",
    );
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "proxy.settings.toast.saveFailed:port in use",
      ),
    );
  });
});
