import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { http, HttpResponse } from "msw";
import { toast } from "sonner";
import i18n from "i18next";
import { describe, expect, it, vi } from "vitest";
import { useSetGlobalProxyUrl, useTestProxy } from "@/hooks/useGlobalProxy";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

// CCS-082: a string rejection from test_proxy_url must reach the toast.
describe("useTestProxy", () => {
  it("shows the backend message for a string rejection", async () => {
    const toastError = vi.spyOn(toast, "error").mockImplementation(() => "");
    server.use(
      http.post("http://tauri.local/test_proxy_url", () =>
        HttpResponse.text("Invalid proxy URL: relative URL without a base", {
          status: 500,
        }),
      ),
    );
    const client = createTestQueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(() => useTestProxy(), { wrapper });

    act(() => {
      result.current.mutate("not a url");
    });

    await waitFor(() => expect(toastError).toHaveBeenCalled());
    expect(toastError).toHaveBeenCalledWith(
      "Invalid proxy URL: relative URL without a base",
    );
    toastError.mockRestore();
  });
});

// CCS-216: rejecting CC Switch's own listener reaches the toast in the UI language.
describe("useSetGlobalProxyUrl", () => {
  it("translates the own-listener rejection by its key", async () => {
    i18n.addResources("zh", "translation", {
      "settings.globalProxy.saveFailed": "保存失败：{{error}}",
      "settings.globalProxy.pointsToSelf": "端口 {{port}} 是 CC Switch 自己",
    });
    const toastError = vi.spyOn(toast, "error").mockImplementation(() => "");
    server.use(
      http.post("http://tauri.local/set_global_proxy_url", () =>
        HttpResponse.json(
          {
            code: "localized",
            key: "settings.globalProxy.pointsToSelf",
            params: { port: "15721" },
            message: "This address is CC Switch's own proxy (port 15721)",
          },
          { status: 500 },
        ),
      ),
    );
    const client = createTestQueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(() => useSetGlobalProxyUrl(), { wrapper });

    act(() => {
      result.current.mutate("http://127.0.0.1:15721");
    });

    await waitFor(() => expect(toastError).toHaveBeenCalled());
    expect(toastError).toHaveBeenCalledWith(
      "保存失败：端口 15721 是 CC Switch 自己",
    );
    toastError.mockRestore();
  });
});
