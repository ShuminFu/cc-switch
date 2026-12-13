import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { http, HttpResponse } from "msw";
import { toast } from "sonner";
import { describe, expect, it, vi } from "vitest";
import { useTestProxy } from "@/hooks/useGlobalProxy";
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
