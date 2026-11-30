import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SettingsSearch } from "@/components/settings/SettingsSearch";
import { findSetting } from "@/lib/settingsRegistry";
import {
  SETTINGS_FOCUS_EVENT,
  requestSettingsFocus,
  revealSetting,
  takePendingSettingsFocus,
} from "@/lib/settingsNavigation";

describe("UX-16: settings search box", () => {
  it("filters settings and opens the chosen one with the keyboard", () => {
    const onSelect = vi.fn();
    render(<SettingsSearch onSelect={onSelect} />);
    const input = screen.getByRole("combobox");
    fireEvent.change(input, { target: { value: "trash" } });
    // The test i18n returns keys, so labels are the keys themselves.
    expect(screen.getAllByRole("option").length).toBeGreaterThan(0);
    fireEvent.change(input, { target: { value: "trash.title" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(onSelect).toHaveBeenCalledWith(findSetting("trash"));
    expect((input as HTMLInputElement).value).toBe("");
  });

  it("says when nothing matches", () => {
    render(<SettingsSearch onSelect={() => undefined} />);
    fireEvent.change(screen.getByRole("combobox"), {
      target: { value: "zzzz-nothing" },
    });
    expect(screen.getByText("settings.search.noResults")).toBeInTheDocument();
  });
});

describe("UX-16: deep links", () => {
  it("records the request for a settings page that mounts later", () => {
    const seen = vi.fn();
    window.addEventListener(SETTINGS_FOCUS_EVENT, seen);
    requestSettingsFocus("sessionSearchIndex");
    window.removeEventListener(SETTINGS_FOCUS_EVENT, seen);
    expect(seen).toHaveBeenCalled();
    expect(takePendingSettingsFocus()).toBe("sessionSearchIndex");
    expect(takePendingSettingsFocus()).toBeUndefined();
  });

  it("ignores unknown ids", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    requestSettingsFocus("no-such-setting");
    expect(takePendingSettingsFocus()).toBeUndefined();
    warn.mockRestore();
  });

  it("opens a closed section and highlights the setting", async () => {
    const container = document.createElement("div");
    container.innerHTML = `
      <div data-settings-section="data" data-state="closed">
        <button data-state="closed">Data</button>
      </div>`;
    document.body.appendChild(container);
    const section = container.querySelector<HTMLElement>(
      '[data-settings-section="data"]',
    )!;
    const trigger = section.querySelector("button")!;
    trigger.addEventListener("click", () => {
      section.setAttribute("data-state", "open");
      trigger.setAttribute("data-state", "open");
      section.insertAdjacentHTML(
        "beforeend",
        '<section data-setting-id="sessionSearchIndex"></section>',
      );
    });

    const target = await revealSetting(findSetting("sessionSearchIndex")!);
    expect(section.getAttribute("data-state")).toBe("open");
    expect(target?.getAttribute("data-setting-id")).toBe("sessionSearchIndex");
    expect(target?.classList.contains("setting-highlight")).toBe(true);
    container.remove();
  });

  it("falls back to the section when the setting has no anchor", async () => {
    const container = document.createElement("div");
    container.innerHTML =
      '<div data-settings-section="trash" data-state="open"></div>';
    document.body.appendChild(container);
    const target = await revealSetting(findSetting("trash")!);
    expect(target?.getAttribute("data-settings-section")).toBe("trash");
    container.remove();
  });
});
