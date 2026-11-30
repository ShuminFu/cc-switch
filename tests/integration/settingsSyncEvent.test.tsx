import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { useAppEventBridge } from "@/hooks/useAppEventBridge";
import { useSettingsForm } from "@/hooks/useSettingsForm";
import { emitTauriEvent } from "../msw/tauriMocks";
import { setSettings } from "../msw/state";

vi.mock("sonner", () => ({
  toast: {
    error: vi.fn(),
    success: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

/** The real event bridge (as mounted by App) next to the settings form. */
function useSettingsFormWithEventBridge() {
  useAppEventBridge("claude", async () => undefined);
  return useSettingsForm();
}

function renderWithQueryClient() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: Infinity } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(() => useSettingsFormWithEventBridge(), { wrapper });
}

/**
 * FIX-12: a background sync status event refetches the settings while the
 * settings form has unsaved edits; the edits must survive while untouched
 * fields pick up the new server values.
 */
describe("settings form vs. background sync events (FIX-12)", () => {
  it.each(["webdav-sync-status-updated", "s3-sync-status-updated"] as const)(
    "%s keeps unsaved edits",
    async (event) => {
      const { result } = renderWithQueryClient();
      await waitFor(() =>
        expect(result.current.settings?.claudeConfigDir).toBe(
          "/default/claude",
        ),
      );

      // Unsaved edits in the form.
      act(() => {
        result.current.updateSettings({
          claudeConfigDir: "/edited/claude",
          showInTray: false,
        });
      });
      expect(result.current.settings?.claudeConfigDir).toBe("/edited/claude");

      // The background sync changed other settings on the backend…
      setSettings({
        codexConfigDir: "/synced/codex",
        minimizeToTrayOnClose: false,
      });
      // …and the backend announces it with the real event.
      act(() => {
        emitTauriEvent(event, { source: "auto", status: "success" });
      });

      await waitFor(() =>
        expect(result.current.settings?.codexConfigDir).toBe("/synced/codex"),
      );
      expect(result.current.settings?.minimizeToTrayOnClose).toBe(false);
      expect(result.current.settings?.claudeConfigDir).toBe("/edited/claude");
      expect(result.current.settings?.showInTray).toBe(false);
    },
  );

  it("an edited field keeps the local value when the server changed it too", async () => {
    const { result } = renderWithQueryClient();
    await waitFor(() => expect(result.current.settings).not.toBeNull());
    act(() => {
      result.current.updateSettings({ claudeConfigDir: "/edited/claude" });
    });
    setSettings({ claudeConfigDir: "/server/claude", codexConfigDir: "/x" });
    act(() => {
      emitTauriEvent("webdav-sync-status-updated", null);
    });
    await waitFor(() =>
      expect(result.current.settings?.codexConfigDir).toBe("/x"),
    );
    // The server value for an edited field does not overwrite the edit.
    expect(result.current.settings?.claudeConfigDir).toBe("/edited/claude");
  });
});
