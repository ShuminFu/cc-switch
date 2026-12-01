/** AX-03: the optional global shortcut for the command palette. */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import {
  DEFAULT_PALETTE_HOTKEY,
  acceleratorFromEvent,
  formatAccelerator,
  keyFromCode,
} from "@/lib/hotkeyAccelerator";
import { PaletteHotkeySettings } from "@/components/settings/PaletteHotkeySettings";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const ev = (code: string, mods: Record<string, boolean> = {}) => ({
  code,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

describe("AX-03 accelerators", () => {
  it("builds accelerators from key events", () => {
    expect(keyFromCode("KeyK")).toBe("K");
    expect(keyFromCode("Digit7")).toBe("7");
    expect(keyFromCode("F12")).toBe("F12");
    expect(keyFromCode("ShiftLeft")).toBeNull();
    expect(
      acceleratorFromEvent(
        ev("Space", { ctrlKey: true, shiftKey: true }),
        false,
      ),
    ).toBe("CmdOrCtrl+Shift+Space");
    expect(
      acceleratorFromEvent(ev("KeyK", { metaKey: true, altKey: true }), true),
    ).toBe("CmdOrCtrl+Alt+K");
    // Shift alone (typing) and lone modifiers are not shortcuts.
    expect(acceleratorFromEvent(ev("KeyK", { shiftKey: true }), false)).toBe(
      null,
    );
    expect(
      acceleratorFromEvent(ev("ControlLeft", { ctrlKey: true }), false),
    ).toBeNull();
  });

  it("formats accelerators per platform", () => {
    expect(formatAccelerator(DEFAULT_PALETTE_HOTKEY, true)).toBe("⌘⇧Space");
    expect(formatAccelerator(DEFAULT_PALETTE_HOTKEY, false)).toBe(
      "Ctrl+Shift+Space",
    );
  });
});

function renderSettings() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <PaletteHotkeySettings />
    </QueryClientProvider>,
  );
}

describe("AX-03 settings", () => {
  it("is off by default and turning it on registers the default shortcut", async () => {
    const calls: unknown[] = [];
    server.use(
      http.post(
        "http://tauri.local/set_palette_hotkey",
        async ({ request }) => {
          const body = (await request.json()) as { shortcut: string | null };
          calls.push(body);
          return HttpResponse.json({
            shortcut: body.shortcut,
            registered: body.shortcut !== null,
            error: null,
          });
        },
      ),
    );
    renderSettings();
    const toggle = await screen.findByRole("switch", {
      name: "settings.paletteHotkey.title",
    });
    await waitFor(() =>
      expect(toggle).toHaveAttribute("aria-checked", "false"),
    );

    fireEvent.click(toggle);
    await waitFor(() =>
      expect(calls).toEqual([{ shortcut: DEFAULT_PALETTE_HOTKEY }]),
    );
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "true"));
    expect(screen.getByText(/Space/)).toBeInTheDocument();
  });

  it("reports a shortcut another app owns instead of failing silently", async () => {
    server.use(
      http.post("http://tauri.local/set_palette_hotkey", () =>
        HttpResponse.json(
          {
            code: "hotkey.conflict",
            message:
              "CmdOrCtrl+Shift+Space could not be registered; another application may be using it (HotKey already registered)",
            params: {
              zh: "快捷键已被占用",
              en: "CmdOrCtrl+Shift+Space could not be registered; another application may be using it (HotKey already registered)",
            },
          },
          { status: 500 },
        ),
      ),
    );
    renderSettings();
    fireEvent.click(
      await screen.findByRole("switch", {
        name: "settings.paletteHotkey.title",
      }),
    );
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("settings.paletteHotkey.conflict");
    // A different combination can be recorded right away.
    expect(
      screen.getByRole("button", { name: "settings.paletteHotkey.change" }),
    ).toBeInTheDocument();
  });

  it("shows a start-up registration failure from the backend", async () => {
    server.use(
      http.post("http://tauri.local/get_palette_hotkey_status", () =>
        HttpResponse.json({
          shortcut: "Alt+Space",
          registered: false,
          error: "Alt+Space could not be registered",
        }),
      ),
    );
    renderSettings();
    const alert = await screen.findByRole("alert");
    expect(alert).toBeInTheDocument();
  });
});
