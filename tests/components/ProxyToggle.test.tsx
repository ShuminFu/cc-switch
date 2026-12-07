import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { ProxyToggle } from "@/components/proxy/ProxyToggle";
import type { AppTakeoverHealth } from "@/types/proxy";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

const TAURI = "http://tauri.local";
const REAPPLY_LABEL = "proxy.takeover.reapply";
const DRIFTED_TOOLTIP = "proxy.takeover.tooltip.drifted";

interface Backend {
  healthCalls: number;
  takeoverBodies: unknown[];
}

const claudeHealth = (drifted: boolean): AppTakeoverHealth[] => [
  { appType: "claude", enabled: true, liveRouted: !drifted, drifted },
  { appType: "codex", enabled: false, liveRouted: false, drifted: false },
];

const installBackend = ({
  running = true,
  claudeTakenOver = true,
  claudeDrifted,
}: {
  running?: boolean;
  claudeTakenOver?: boolean;
  claudeDrifted: boolean;
}): Backend => {
  const backend: Backend = { healthCalls: 0, takeoverBodies: [] };
  server.use(
    http.post(`${TAURI}/get_proxy_status`, () =>
      HttpResponse.json({
        running,
        address: "127.0.0.1",
        port: 15721,
        active_connections: 0,
        total_requests: 0,
        success_requests: 0,
        failed_requests: 0,
        success_rate: 0,
        uptime_seconds: 0,
        current_provider: null,
        current_provider_id: null,
        last_request_at: null,
        last_error: null,
        failover_count: 0,
        active_targets: [],
      }),
    ),
    http.post(`${TAURI}/get_proxy_takeover_status`, () =>
      HttpResponse.json({
        claude: claudeTakenOver,
        codex: false,
        gemini: false,
        grokbuild: false,
        opencode: false,
        openclaw: false,
        hermes: false,
      }),
    ),
    http.post(`${TAURI}/get_proxy_takeover_health`, () => {
      backend.healthCalls += 1;
      return HttpResponse.json(claudeHealth(claudeDrifted));
    }),
    http.post(`${TAURI}/set_proxy_takeover_for_app`, async ({ request }) => {
      backend.takeoverBodies.push(await request.json());
      return HttpResponse.json(null);
    }),
  );
  return backend;
};

const renderToggle = () => {
  const queryClient = createTestQueryClient();
  return render(
    <QueryClientProvider client={queryClient}>
      <ProxyToggle activeApp="claude" />
    </QueryClientProvider>,
  );
};

describe("ProxyToggle takeover drift", () => {
  it("flags a drifted takeover and re-applies it on click", async () => {
    const backend = installBackend({ claudeDrifted: true });
    renderToggle();

    const reapply = await screen.findByRole("button", { name: REAPPLY_LABEL });
    expect(screen.getByTitle(DRIFTED_TOOLTIP)).toBeInTheDocument();
    expect(screen.getByRole("switch")).toBeChecked();

    const healthCallsBefore = backend.healthCalls;
    await userEvent.click(reapply);

    await waitFor(() =>
      expect(backend.takeoverBodies).toEqual([
        { appType: "claude", enabled: true },
      ]),
    );
    await waitFor(() =>
      expect(backend.healthCalls).toBeGreaterThan(healthCallsBefore),
    );
  });

  it("shows no drift warning for a healthy takeover", async () => {
    const backend = installBackend({ claudeDrifted: false });
    renderToggle();

    await waitFor(() => expect(screen.getByRole("switch")).toBeChecked());
    await waitFor(() => expect(backend.healthCalls).toBeGreaterThan(0));

    expect(screen.queryByRole("button", { name: REAPPLY_LABEL })).toBeNull();
    expect(screen.queryByTitle(DRIFTED_TOOLTIP)).toBeNull();
  });

  it("ignores drift reported for an app whose takeover is off", async () => {
    const backend = installBackend({
      claudeTakenOver: false,
      claudeDrifted: true,
    });
    renderToggle();

    await waitFor(() => expect(backend.healthCalls).toBeGreaterThan(0));

    expect(screen.getByRole("switch")).not.toBeChecked();
    expect(screen.queryByRole("button", { name: REAPPLY_LABEL })).toBeNull();
    expect(screen.queryByTitle(DRIFTED_TOOLTIP)).toBeNull();
  });

  it("does not query takeover health while the proxy is stopped", async () => {
    const backend = installBackend({ running: false, claudeDrifted: true });
    renderToggle();

    await waitFor(() => expect(screen.getByRole("switch")).toBeChecked());
    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(backend.healthCalls).toBe(0);
    expect(screen.queryByRole("button", { name: REAPPLY_LABEL })).toBeNull();
    expect(screen.queryByTitle(DRIFTED_TOOLTIP)).toBeNull();
  });
});
