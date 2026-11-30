import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { LiveDriftBanner } from "@/components/ux/LiveDriftBanner";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";
import { expectNoSeriousA11yViolations } from "../utils/axe";

function renderBanner() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <LiveDriftBanner />
    </QueryClientProvider>,
  );
}

describe("UX-08 live config drift banner", () => {
  it("shows pending drift from the backend and resolves with 'keep mine'", async () => {
    const resolved: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_live_config_drift", () =>
        HttpResponse.json([
          { app: "claude", path: "/h/.claude/settings.json", deleted: false },
        ]),
      ),
      http.post(
        "http://tauri.local/resolve_live_config_drift",
        async ({ request }) => {
          resolved.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );
    renderBanner();
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("/h/.claude/settings.json");
    await expectNoSeriousA11yViolations();

    fireEvent.click(screen.getByRole("button", { name: "ux.drift.keepMine" }));
    await waitFor(() =>
      expect(resolved).toEqual([{ app: "claude", action: "keep" }]),
    );
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("appears when the backend emits live-config-drift and can restore", async () => {
    const resolved: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_live_config_drift", () =>
        HttpResponse.json([]),
      ),
      http.post(
        "http://tauri.local/resolve_live_config_drift",
        async ({ request }) => {
          resolved.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );
    renderBanner();
    expect(screen.queryByRole("alert")).toBeNull();
    // Give the listener a tick to register.
    await new Promise((r) => setTimeout(r, 0));
    emitTauriEvent("live-config-drift", {
      app: "codex",
      path: "/h/.codex/config.toml",
      deleted: false,
    });
    await screen.findByRole("alert");
    fireEvent.click(screen.getByRole("button", { name: "ux.drift.restore" }));
    await waitFor(() =>
      expect(resolved).toEqual([{ app: "codex", action: "restore" }]),
    );
  });
});
