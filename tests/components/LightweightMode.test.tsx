import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  isLightweightMode: vi.fn(),
  enterLightweightMode: vi.fn(),
  exitLightweightMode: vi.fn(),
}));
vi.mock("@/lib/api/settings", () => ({ settingsApi: api }));
const toastMock = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

import { WindowSettings } from "@/components/settings/WindowSettings";
import {
  isLightweightShortcut,
  useLightweightModeShortcut,
} from "@/hooks/useLightweightMode";
import type { SettingsFormState } from "@/hooks/useSettings";

function wrap(ui: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
}

const settings = { minimizeToTrayOnClose: true } as SettingsFormState;

function ShortcutHost() {
  useLightweightModeShortcut();
  return null;
}

describe("lightweight mode (FEAT-06)", () => {
  beforeEach(() => {
    api.isLightweightMode.mockResolvedValue(false);
    api.enterLightweightMode.mockResolvedValue(undefined);
    api.exitLightweightMode.mockResolvedValue(undefined);
  });

  it("is a settings toggle bound to the backend state", async () => {
    wrap(<WindowSettings settings={settings} onChange={() => {}} />);
    const toggle = await screen.findByRole("switch", {
      name: "settings.lightweightMode.title",
    });
    await waitFor(() => expect(api.isLightweightMode).toHaveBeenCalled());
    expect(toggle).not.toBeChecked();

    fireEvent.click(toggle);
    await waitFor(() => expect(api.enterLightweightMode).toHaveBeenCalled());
    await waitFor(() => expect(toggle).toBeChecked());

    fireEvent.click(toggle);
    await waitFor(() => expect(api.exitLightweightMode).toHaveBeenCalled());
  });

  it("mentions the keyboard shortcut", async () => {
    wrap(<WindowSettings settings={settings} onChange={() => {}} />);
    expect(
      await screen.findByText(/settings\.lightweightMode\.shortcutHint/),
    ).toBeInTheDocument();
  });

  it("shows a toast when switching fails", async () => {
    api.enterLightweightMode.mockRejectedValue(new Error("no tray"));
    wrap(<WindowSettings settings={settings} onChange={() => {}} />);
    fireEvent.click(
      await screen.findByRole("switch", {
        name: "settings.lightweightMode.title",
      }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.lightweightMode.failed",
      ),
    );
  });

  it("Cmd/Ctrl+Shift+L enters lightweight mode", async () => {
    wrap(<ShortcutHost />);
    fireEvent.keyDown(window, { key: "L", ctrlKey: true, shiftKey: true });
    await waitFor(() =>
      expect(api.enterLightweightMode).toHaveBeenCalledTimes(1),
    );
    fireEvent.keyDown(window, { key: "l", ctrlKey: true });
    expect(api.enterLightweightMode).toHaveBeenCalledTimes(1);
  });

  it("matches only the shortcut chord", () => {
    const ev = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);
    expect(
      isLightweightShortcut(ev({ key: "l", metaKey: true, shiftKey: true })),
    ).toBe(true);
    expect(isLightweightShortcut(ev({ key: "l", shiftKey: true }))).toBe(false);
    expect(
      isLightweightShortcut(
        ev({ key: "l", ctrlKey: true, shiftKey: true, altKey: true }),
      ),
    ).toBe(false);
  });
});
