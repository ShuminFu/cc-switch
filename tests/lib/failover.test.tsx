import type { ReactNode } from "react";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it } from "vitest";
import { useProviderHealth } from "@/lib/query/failover";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";

let healthCalls = 0;

const healthResponse = {
  provider_id: "p1",
  app_type: "claude",
  is_healthy: true,
  consecutive_failures: 0,
  last_success_at: null,
  last_failure_at: null,
  last_error: null,
  updated_at: "2026-01-01T00:00:00Z",
};

function createWrapper() {
  const client = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return wrapper;
}

/** Let pending microtasks / fetches settle without advancing the 5 s poll. */
const flush = async () => {
  for (let i = 0; i < 5; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
};

describe("useProviderHealth", () => {
  beforeEach(() => {
    healthCalls = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_provider_health`, () => {
        healthCalls += 1;
        return HttpResponse.json(healthResponse);
      }),
    );
  });

  it("useProviderHealth does not fetch when enabled=false", async () => {
    const { result } = renderHook(
      () => useProviderHealth("p1", "claude", { enabled: false }),
      { wrapper: createWrapper() },
    );

    await flush();

    expect(healthCalls).toBe(0);
    expect(result.current.data).toBeUndefined();
    expect(result.current.fetchStatus).toBe("idle");
  });

  it("fetches when enabled is omitted", async () => {
    const { result } = renderHook(() => useProviderHealth("p1", "claude"), {
      wrapper: createWrapper(),
    });

    await waitFor(() => expect(result.current.data).toEqual(healthResponse));
    expect(healthCalls).toBe(1);
  });

  it("does not fetch without a provider id even when enabled", async () => {
    renderHook(() => useProviderHealth("", "claude", { enabled: true }), {
      wrapper: createWrapper(),
    });

    await flush();

    expect(healthCalls).toBe(0);
  });

  it("starts fetching when enabled flips to true", async () => {
    const { result, rerender } = renderHook(
      ({ enabled }: { enabled: boolean }) =>
        useProviderHealth("p1", "claude", { enabled }),
      { wrapper: createWrapper(), initialProps: { enabled: false } },
    );

    await flush();
    expect(healthCalls).toBe(0);

    rerender({ enabled: true });

    await waitFor(() => expect(result.current.data).toEqual(healthResponse));
    expect(healthCalls).toBe(1);
  });
});
