import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { useSettings } from "@/hooks/useSettings";
import { server } from "../msw/server";
import { getSettings, setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI = "http://tauri.local";

function capture(command: string) {
  const bodies: unknown[] = [];
  server.events.on("request:start", async ({ request }) => {
    if (request.url === `${TAURI}/${command}`) {
      bodies.push(await request.clone().json());
    }
  });
  return bodies;
}

describe("settings autosave sends a patch (CCS-1028)", () => {
  afterEach(() => server.events.removeAllListeners("request:start"));

  it("keeps a value changed elsewhere and sends only the toggled key", async () => {
    setSettings({ firstRunNoticeConfirmed: false, showInTray: true });
    const patches = capture("patch_settings");
    const saves = capture("save_settings");
    const client = createTestQueryClient();
    const { result } = renderHook(() => useSettings(), {
      wrapper: ({ children }: { children: ReactNode }) => (
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      ),
    });
    await waitFor(() => expect(result.current.settings).not.toBeNull());

    // The onboarding wizard / tray acknowledges the notice meanwhile; the
    // settings form still holds the old value.
    setSettings({ firstRunNoticeConfirmed: true });
    expect(result.current.settings?.firstRunNoticeConfirmed).toBe(false);

    await act(async () => {
      await result.current.autoSaveSettings({ showInTray: false });
    });

    expect(patches).toEqual([{ patch: { showInTray: false } }]);
    expect(saves).toEqual([]);
    expect(getSettings().firstRunNoticeConfirmed).toBe(true);
    expect(getSettings().showInTray).toBe(false);
  });

  it("saves keys patch_settings refuses on top of the backend settings", async () => {
    setSettings({ firstRunNoticeConfirmed: false });
    const saves: Array<{ settings: Record<string, unknown> }> = [];
    server.use(
      http.post(`${TAURI}/save_settings`, async ({ request }) => {
        const body = (await request.json()) as {
          settings: Record<string, unknown>;
        };
        saves.push(body);
        setSettings(body.settings);
        return HttpResponse.json(true);
      }),
    );
    const client = createTestQueryClient();
    const { result } = renderHook(() => useSettings(), {
      wrapper: ({ children }: { children: ReactNode }) => (
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      ),
    });
    await waitFor(() => expect(result.current.settings).not.toBeNull());
    setSettings({ firstRunNoticeConfirmed: true });

    await act(async () => {
      await result.current.autoSaveSettings({
        unifyCodexSessionHistory: true,
      });
    });

    expect(saves).toHaveLength(1);
    expect(saves[0].settings.unifyCodexSessionHistory).toBe(true);
    expect(saves[0].settings.firstRunNoticeConfirmed).toBe(true);
    expect(getSettings().firstRunNoticeConfirmed).toBe(true);
  });
});
