import { Suspense } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";
import type { View } from "@/components/app/types";
import type { AppId } from "@/lib/api";
import { ThemeProvider } from "@/components/theme-provider";
import { http, HttpResponse } from "msw";
import { server } from "../msw/server";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";
import { seriousAxeViolations } from "../utils/axe";

vi.mock("@/components/UpdateBadge", () => ({ UpdateBadge: () => null }));
// sonner needs matchMedia, which jsdom lacks.
vi.mock("@/components/ui/sonner", () => ({ Toaster: () => null }));

beforeAll(() => {
  if (!Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = () => {};
  }
});

/** Every routable view, with an app that offers it (CCS-733). */
const VIEWS: Array<[View, AppId]> = [
  ["providers", "claude"],
  ["settings", "claude"],
  ["prompts", "claude"],
  ["skills", "claude"],
  ["skillsDiscovery", "claude"],
  ["mcp", "claude"],
  ["universal", "claude"],
  ["sessions", "claude"],
  ["workspace", "openclaw"],
  ["openclawEnv", "openclaw"],
  ["openclawTools", "openclaw"],
  ["openclawAgents", "openclaw"],
  ["hermesMemory", "hermes"],
];

/**
 * Waits until the view's queries have settled and no loading spinner is
 * left (CCS-1401: instead of a fixed sleep before axe).
 */
const settled = async (client: QueryClient) => {
  await waitFor(() => {
    expect(client.isFetching()).toBe(0);
    expect(document.querySelector(".animate-spin")).toBeNull();
  });
};

let client: QueryClient;

const renderView = async (view: View, app: AppId) => {
  localStorage.setItem("cc-switch-last-view", view);
  localStorage.setItem("cc-switch-last-app", app);
  setSettings({ firstRunNoticeConfirmed: true });
  const { default: App } = await import("@/App");
  client = createTestQueryClient();
  render(
    <QueryClientProvider client={client}>
      <ThemeProvider>
        <Suspense fallback={null}>
          <App />
        </Suspense>
      </ThemeProvider>
    </QueryClientProvider>,
  );
  await waitFor(
    () => {
      expect(screen.queryByTestId("view-skeleton")).not.toBeInTheDocument();
      expect(
        document.querySelector("main")?.textContent?.length,
      ).toBeGreaterThan(0);
    },
    { timeout: 10000 },
  );
  await settled(client);
};

describe(
  "axe: zero serious violations per view (CCS-733)",
  { timeout: 30000 },
  () => {
    it.each(VIEWS)("%s view (%s)", async (view, app) => {
      await renderView(view, app);
      expect(await seriousAxeViolations()).toEqual([]);
    });
  },
);

describe(
  "axe: settings tabs and shell dialogs (CCS-733)",
  { timeout: 30000 },
  () => {
    it.each(["proxy", "auth", "advanced", "usage", "about"])(
      "settings %s tab",
      async (tab) => {
        const user = userEvent.setup();
        await renderView("settings", "claude");
        const labels: Record<string, string> = {
          proxy: "settings.tabProxy",
          auth: "settings.tabAuth",
          advanced: "settings.tabAdvanced",
          usage: "usage.title",
          about: "common.about",
        };
        await user.click(screen.getByRole("tab", { name: labels[tab] }));
        await settled(client);
        expect(await seriousAxeViolations()).toEqual([]);
      },
    );

    it("command palette and shortcut cheat sheet", async () => {
      const user = userEvent.setup();
      await renderView("providers", "claude");
      await user.keyboard("{Control>}k{/Control}");
      await screen.findByRole("combobox");
      expect(await seriousAxeViolations()).toEqual([]);
      await user.keyboard("{Escape}");
      await waitFor(() =>
        expect(screen.queryByRole("combobox")).not.toBeInTheDocument(),
      );
      await user.keyboard("?");
      await screen.findByRole("dialog");
      expect(await seriousAxeViolations()).toEqual([]);
    });

    it("mini switcher window (CCS-1321)", async () => {
      server.use(
        http.post("http://tauri.local/get_quick_switch_entries", () =>
          HttpResponse.json([
            {
              appType: "claude",
              entries: [
                {
                  appType: "claude",
                  providerId: "a",
                  name: "Alpha",
                  isCurrent: true,
                  section: "pinned",
                  pinned: true,
                  health: "healthy",
                },
                {
                  appType: "claude",
                  providerId: "b",
                  name: "Beta",
                  isCurrent: false,
                  section: "other",
                  pinned: false,
                  health: null,
                },
              ],
            },
          ]),
        ),
      );
      const { MiniSwitcherRoot } = await import(
        "@/components/miniSwitcher/MiniSwitcherRoot"
      );
      client = createTestQueryClient();
      render(
        <QueryClientProvider client={client}>
          <ThemeProvider>
            <MiniSwitcherRoot />
          </ThemeProvider>
        </QueryClientProvider>,
      );
      await screen.findByText("Beta");
      await settled(client);
      expect(await seriousAxeViolations()).toEqual([]);
    });

    it("offers a skip link to the main content", async () => {
      await renderView("providers", "claude");
      const link = screen.getByRole("link", { name: "a11y.skipToContent" });
      expect(link).toHaveAttribute("href", "#main-content");
      expect(document.getElementById("main-content")?.tagName).toBe("MAIN");
    });
  },
);
