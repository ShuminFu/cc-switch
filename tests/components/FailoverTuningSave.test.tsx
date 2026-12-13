import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoFailoverConfigPanel } from "@/components/proxy/AutoFailoverConfigPanel";
import { FailoverQueueManager } from "@/components/proxy/FailoverQueueManager";
import { server } from "../msw/server";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: unknown) =>
      typeof options === "string" ? options : key,
  }),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn() },
}));

const TAURI = "http://tauri.local";

/** A tiny stand-in for the proxy_config row, with the backend's column rules. */
function createBackend() {
  const row = {
    appType: "claude",
    enabled: true,
    autoFailoverEnabled: false,
    maxRetries: 3,
    streamingFirstByteTimeout: 60,
    streamingIdleTimeout: 120,
    nonStreamingTimeout: 600,
    circuitFailureThreshold: 4,
    circuitSuccessThreshold: 2,
    circuitTimeoutSeconds: 60,
    circuitErrorRateThreshold: 0.6,
    circuitMinRequests: 10,
  };
  const savedPayloads: Record<string, unknown>[] = [];

  server.use(
    http.post(`${TAURI}/get_proxy_config_for_app`, () =>
      HttpResponse.json({ ...row }),
    ),
    http.post(`${TAURI}/get_auto_failover_enabled`, () =>
      HttpResponse.json(row.autoFailoverEnabled),
    ),
    http.post(`${TAURI}/set_auto_failover_enabled`, async ({ request }) => {
      const body = (await request.json()) as { enabled: boolean };
      row.autoFailoverEnabled = body.enabled;
      return HttpResponse.json(null);
    }),
    http.post(`${TAURI}/update_proxy_config_for_app`, async ({ request }) => {
      const { config } = (await request.json()) as {
        config: Record<string, unknown>;
      };
      savedPayloads.push(config);
      // Old backend behaviour would copy these back into the row.
      if ("enabled" in config) row.enabled = config.enabled as boolean;
      if ("autoFailoverEnabled" in config) {
        row.autoFailoverEnabled = config.autoFailoverEnabled as boolean;
      }
      row.maxRetries = config.maxRetries as number;
      return HttpResponse.json(null);
    }),
  );

  return { row, savedPayloads };
}

describe("failover tuning save", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("does not send or reset the auto-failover and takeover flags", async () => {
    const backend = createBackend();
    const queryClient = new QueryClient({
      defaultOptions: {
        queries: { retry: false },
        mutations: { retry: false },
      },
    });
    render(
      <QueryClientProvider client={queryClient}>
        <FailoverQueueManager appType="claude" />
        <AutoFailoverConfigPanel appType="claude" />
      </QueryClientProvider>,
    );

    // The tuning form loads (and caches) the row while auto-failover is still off.
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "保存" })).toBeEnabled(),
    );
    const toggle = await screen.findByRole("switch");
    expect(toggle).toHaveAttribute("aria-checked", "false");

    fireEvent.click(toggle);
    await waitFor(() => expect(backend.row.autoFailoverEnabled).toBe(true));
    await waitFor(() =>
      expect(screen.getByRole("switch")).toHaveAttribute(
        "aria-checked",
        "true",
      ),
    );

    fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => expect(backend.savedPayloads).toHaveLength(1));

    const payload = backend.savedPayloads[0];
    expect(payload).not.toHaveProperty("enabled");
    expect(payload).not.toHaveProperty("autoFailoverEnabled");
    expect(payload).toMatchObject({ appType: "claude", maxRetries: 3 });

    expect(backend.row.autoFailoverEnabled).toBe(true);
    expect(backend.row.enabled).toBe(true);
    await waitFor(() =>
      expect(screen.getByRole("switch")).toHaveAttribute(
        "aria-checked",
        "true",
      ),
    );
  });
});
