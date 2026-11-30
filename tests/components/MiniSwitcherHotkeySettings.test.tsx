import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  setHotkey: vi.fn(),
  showWindow: vi.fn(),
}));

vi.mock("@/lib/api/quickSwitch", () => ({
  quickSwitchApi: {
    setHotkey: (...a: unknown[]) => api.setHotkey(...a),
    showWindow: (...a: unknown[]) => api.showWindow(...a),
  },
}));

import { MiniSwitcherHotkeySettings } from "@/components/settings/MiniSwitcherHotkeySettings";

async function record(
  button: HTMLElement,
  code: string,
  mods: Record<string, boolean>,
) {
  fireEvent.click(button);
  await act(async () => {
    fireEvent.keyDown(button, { code, key: code, ...mods });
  });
}

describe("mini switcher hotkey setting (CCS-729)", () => {
  beforeEach(() => {
    api.setHotkey.mockReset();
    api.showWindow.mockReset();
  });

  it("saves a recorded free hotkey through the backend", async () => {
    api.setHotkey.mockResolvedValue("CmdOrCtrl+Shift+Space");
    const onSaved = vi.fn();
    render(<MiniSwitcherHotkeySettings value={undefined} onSaved={onSaved} />);
    const button = screen.getByTestId("mini-switcher-hotkey");

    await record(button, "Space", { ctrlKey: true, shiftKey: true });

    expect(api.setHotkey).toHaveBeenCalledWith("CmdOrCtrl+Shift+Space");
    expect(onSaved).toHaveBeenCalledWith("CmdOrCtrl+Shift+Space");
    expect(button).toHaveTextContent("CmdOrCtrl+Shift+Space");
  });

  it("refuses an in-app shortcut without calling the backend", async () => {
    const onSaved = vi.fn();
    render(<MiniSwitcherHotkeySettings value={undefined} onSaved={onSaved} />);

    await record(screen.getByTestId("mini-switcher-hotkey"), "KeyK", {
      ctrlKey: true,
    });

    expect(api.setHotkey).not.toHaveBeenCalled();
    expect(onSaved).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "settings.miniSwitcher.errorApp",
    );
  });

  it("refuses a modifier-less key", async () => {
    render(<MiniSwitcherHotkeySettings value={undefined} onSaved={vi.fn()} />);
    await record(screen.getByTestId("mini-switcher-hotkey"), "KeyK", {
      shiftKey: true,
    });
    expect(api.setHotkey).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "settings.miniSwitcher.errorModifier",
    );
  });

  it("shows the backend's conflict when another application holds the hotkey", async () => {
    api.setHotkey.mockRejectedValue(
      JSON.stringify({ kind: "inUse", message: "already registered" }),
    );
    const onSaved = vi.fn();
    render(
      <MiniSwitcherHotkeySettings value="Alt+Shift+P" onSaved={onSaved} />,
    );
    const button = screen.getByTestId("mini-switcher-hotkey");

    await record(button, "KeyM", { altKey: true, shiftKey: true });

    expect(api.setHotkey).toHaveBeenCalledWith("Alt+Shift+M");
    expect(onSaved).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "settings.miniSwitcher.errorInUse",
    );
    // The saved hotkey is shown again.
    expect(button).toHaveTextContent("Alt+Shift+P");
  });

  it("clears the hotkey", async () => {
    api.setHotkey.mockResolvedValue(null);
    const onSaved = vi.fn();
    render(
      <MiniSwitcherHotkeySettings value="Alt+Shift+P" onSaved={onSaved} />,
    );
    await act(async () => {
      fireEvent.click(screen.getByText("settings.miniSwitcher.clear"));
    });
    expect(api.setHotkey).toHaveBeenCalledWith(null);
    expect(onSaved).toHaveBeenCalledWith(undefined);
  });
});
