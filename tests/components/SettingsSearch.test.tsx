import fs from "node:fs";
import path from "node:path";
import { QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { TFunction } from "i18next";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { SettingsPage } from "@/components/settings/SettingsPage";
import {
  SETTINGS_INDEX,
  parseSettingsHash,
  searchSettings,
  settingsHash,
} from "@/components/settings/settingsIndex";
import { ThemeProvider } from "@/components/theme-provider";
import {
  buildPaletteActions,
  filterPaletteActions,
} from "@/components/palette/paletteActions";
import type { PaletteHost } from "@/components/palette/types";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => ({
    hasUpdate: false,
    updateInfo: null,
    checkUpdate: vi.fn(),
    resetDismiss: vi.fn(),
    isChecking: false,
  }),
}));

beforeAll(() => {
  if (!Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = () => {};
  }
});

const localesDir = path.resolve(__dirname, "../../src/i18n/locales");
const locales = fs
  .readdirSync(localesDir)
  .filter((f) => f.endsWith(".json"))
  .map((f) => f.replace(/\.json$/, ""));

const readTree = (file: string): Record<string, unknown> =>
  JSON.parse(fs.readFileSync(file, "utf8"));
const mergeTrees = (
  a: Record<string, unknown>,
  b: Record<string, unknown>,
): Record<string, unknown> => {
  const out = { ...a };
  for (const [key, value] of Object.entries(b)) {
    out[key] =
      typeof value === "object" && typeof out[key] === "object"
        ? mergeTrees(
            out[key] as Record<string, unknown>,
            value as Record<string, unknown>,
          )
        : value;
  }
  return out;
};

/**
 * A t() over one language (no fallback), as the app renders the settings
 * view: the main locale plus the views' copy (CCS-1103).
 */
const tFor = (locale: string): TFunction => {
  const data = mergeTrees(
    readTree(path.join(localesDir, `${locale}.json`)),
    readTree(path.join(localesDir, `../features/views/${locale}.json`)),
  );
  return ((key: string, options?: Record<string, unknown>) => {
    let node: unknown = data;
    for (const part of key.split(".")) {
      node = (node as Record<string, unknown> | undefined)?.[part];
    }
    if (typeof node !== "string") return key;
    return node.replace(/\{\{(\w+)\}\}/g, (_, name) =>
      String(options?.[name] ?? ""),
    );
  }) as TFunction;
};

describe("settings index (CCS-736)", () => {
  it.each(locales)("finds every setting by its %s label", (locale) => {
    const t = tFor(locale);
    for (const entry of SETTINGS_INDEX) {
      const label = t(entry.labelKey);
      expect(label, `${locale}: ${entry.labelKey} is translated`).not.toBe(
        entry.labelKey,
      );
      const ids = searchSettings(label, t).map((e) => e.id);
      expect(ids, `${locale}: "${label}"`).toContain(entry.id);
    }
  });

  it("ranks label matches first and also matches English in other locales", () => {
    const zh = tFor("zh");
    const en = tFor("en");
    expect(searchSettings("Minimize", zh, en)[0]?.id).toBe("minimizeToTray");
    expect(searchSettings("", zh)).toEqual([]);
  });

  it("has unique ids and round-trips deep links", () => {
    const ids = SETTINGS_INDEX.map((e) => e.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of ids) expect(parseSettingsHash(settingsHash(id))).toBe(id);
    expect(parseSettingsHash("#settings/nope")).toBeNull();
  });
});

const renderSettings = (anchor?: string) =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ThemeProvider>
        <SettingsPage open onOpenChange={vi.fn()} anchor={anchor} />
      </ThemeProvider>
    </QueryClientProvider>,
  );

describe("settings search in the page (CCS-736)", { timeout: 60000 }, () => {
  it("reveals every setting from the search box", async () => {
    const user = userEvent.setup();
    renderSettings();
    const input = await screen.findByRole(
      "searchbox",
      { name: "settings.search.placeholder" },
      { timeout: 5000 },
    );
    for (const entry of SETTINGS_INDEX.filter((e) => !e.conditional)) {
      fireEvent.change(input, { target: { value: entry.labelKey } });
      const result = document.querySelector<HTMLElement>(
        `[data-settings-result="${entry.id}"]`,
      );
      expect(result, `result for ${entry.id}`).not.toBeNull();
      await user.click(result!);
      await waitFor(() => {
        const anchor = document.querySelector(
          `[data-settings-anchor="${entry.id}"]`,
        );
        expect(anchor, `anchor ${entry.id}`).not.toBeNull();
        expect(anchor).toHaveAttribute("data-settings-highlight");
      });
    }
  });

  it("every setting control on the general, proxy and advanced tabs is indexed", async () => {
    const user = userEvent.setup();
    renderSettings();
    const tabs = await screen.findAllByRole("tab", {}, { timeout: 5000 });
    for (const name of [
      "settings.tabGeneral",
      "settings.tabProxy",
      "settings.tabAdvanced",
    ]) {
      await user.click(tabs.find((tab) => tab.textContent === name)!);
      const panel = await screen.findByRole("tabpanel");
      await waitFor(() =>
        expect(within(panel).getAllByRole("heading").length).toBeGreaterThan(0),
      );
      const controls = [
        ...panel.querySelectorAll("h3, [role='switch']"),
      ].filter((el) => !el.closest("[role='dialog']"));
      for (const control of controls) {
        expect(
          control.closest("[data-settings-anchor]"),
          `${name}: "${control.textContent || control.getAttribute("aria-label")}" has no settings anchor`,
        ).not.toBeNull();
      }
    }
  });

  it("opens a deep-linked setting inside a closed accordion", async () => {
    renderSettings("logConfig");
    await waitFor(
      () => {
        const anchor = document.querySelector(
          '[data-settings-anchor="logConfig"]',
        );
        expect(anchor).toHaveAttribute("data-state", "open");
        expect(anchor).toHaveAttribute("data-settings-highlight");
      },
      { timeout: 5000 },
    );
    expect(
      screen.getByRole("tab", { name: "settings.tabAdvanced" }),
    ).toHaveAttribute("data-state", "active");
  });
});

describe(
  "settings deep links and palette (CCS-736)",
  { timeout: 30000 },
  () => {
    it("opens #settings/<id> from the app shell", async () => {
      localStorage.setItem("cc-switch-last-view", "providers");
      setSettings({ firstRunNoticeConfirmed: true });
      window.location.hash = settingsHash("globalProxy");
      try {
        const { default: App } = await import("@/App");
        render(
          <QueryClientProvider client={createTestQueryClient()}>
            <ThemeProvider>
              <App />
            </ThemeProvider>
          </QueryClientProvider>,
        );
        await waitFor(
          () => {
            const anchor = document.querySelector(
              '[data-settings-anchor="globalProxy"]',
            );
            expect(anchor).toHaveAttribute("data-state", "open");
          },
          { timeout: 8000 },
        );
        expect(
          screen.getByRole("tab", { name: "settings.tabProxy" }),
        ).toHaveAttribute("data-state", "active");
      } finally {
        window.location.hash = "";
      }
    });

    it("lists every setting in the command palette once the user types", () => {
      const host = {
        activeApp: "claude",
        visibleApps: {},
        currentView: "providers",
        hasSkillsSupport: true,
        hasSessionSupport: true,
        providers: {},
        currentProviderId: "",
        enableLocalProxy: false,
        setActiveApp: vi.fn(),
        navigate: vi.fn(),
        openSettings: vi.fn(),
        switchProvider: vi.fn(),
        openAddProvider: vi.fn(),
        runPanelAction: vi.fn(),
        openCheatSheet: vi.fn(),
        openSession: vi.fn(),
      } as unknown as PaletteHost;
      const t = tFor("en");
      const actions = buildPaletteActions(t, host);
      for (const entry of SETTINGS_INDEX) {
        const action = actions.find((a) => a.id === `setting.${entry.id}`);
        expect(action).toBeDefined();
        expect(
          filterPaletteActions(actions, t(entry.labelKey)).map((a) => a.id),
        ).toContain(`setting.${entry.id}`);
      }
      expect(
        filterPaletteActions(actions, "").some((a) =>
          a.id.startsWith("setting."),
        ),
      ).toBe(false);
      actions.find((a) => a.id === "setting.logConfig")!.run();
      expect(host.openSettings).toHaveBeenCalledWith("advanced", "logConfig");
    });
  },
);
