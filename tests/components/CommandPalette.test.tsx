import type { ReactNode } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { beforeAll, describe, expect, it, vi } from "vitest";
import CommandPalette from "@/components/palette/CommandPalette";
import {
  SETTINGS_TABS,
  VIEW_ENTRIES,
  buildPaletteActions,
} from "@/components/palette/paletteActions";
import type { PaletteHost } from "@/components/palette/types";
import type { Provider, VisibleApps } from "@/types";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

beforeAll(() => {
  if (!Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = () => {};
  }
});

const allApps: VisibleApps = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
};

const provider = (id: string, name: string, sortIndex = 0): Provider =>
  ({ id, name, settingsConfig: {}, sortIndex }) as Provider;

const makeHost = (overrides: Partial<PaletteHost> = {}): PaletteHost => ({
  activeApp: "claude",
  visibleApps: allApps,
  currentView: "providers",
  hasSkillsSupport: true,
  hasSessionSupport: true,
  providers: {
    a: provider("a", "Alpha", 0),
    b: provider("b", "Beta", 1),
  },
  currentProviderId: "a",
  enableLocalProxy: true,
  setActiveApp: vi.fn(),
  navigate: vi.fn(),
  openSettings: vi.fn(),
  switchProvider: vi.fn(),
  openAddProvider: vi.fn(),
  runPanelAction: vi.fn(),
  openCheatSheet: vi.fn(),
  openSession: vi.fn(),
  ...overrides,
});

const t = ((key: string) => key) as never;

const wrap = (ui: ReactNode) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {ui}
  </QueryClientProvider>
);

describe("buildPaletteActions (CCS-725)", () => {
  it("reaches every primary action of the app shell", () => {
    const actions = buildPaletteActions(
      t,
      makeHost(),
      {
        isRunning: false,
        takeoverEnabled: false,
        setTakeover: vi.fn(),
        startServer: vi.fn(),
        stopServer: vi.fn(),
      },
      {
        scope: "claude",
        profiles: [
          {
            id: "p1",
            name: "Work",
            payload: {} as never,
          },
        ],
        currentId: null,
        apply: vi.fn(),
      },
    );
    const ids = new Set(actions.map((a) => a.id));
    const expected = [
      "action.addProvider",
      "action.addPrompt",
      "action.addMcp",
      "action.importMcp",
      "action.importSkills",
      "action.installSkillZip",
      "action.restoreSkills",
      "action.skillsDiscovery.refresh-repos",
      "action.skillsDiscovery.manage-repos",
      "provider.a",
      "provider.b",
      "proxy.takeover",
      "proxy.server",
      "profile.p1",
      "help.shortcuts",
      ...Object.keys(allApps).map((app) => `app.${app}`),
      ...SETTINGS_TABS.map(({ tab }) => `settings.${tab}`),
      // Views available for Claude.
      "view.providers",
      "view.settings",
      "view.prompts",
      "view.skills",
      "view.skillsDiscovery",
      "view.mcp",
      "view.universal",
      "view.sessions",
    ];
    for (const id of expected) expect(ids).toContain(id);
  });

  it("offers every routable view for the app that has it", () => {
    const reachable = new Set<string>();
    for (const app of ["claude", "openclaw", "hermes"] as const) {
      for (const action of buildPaletteActions(
        t,
        makeHost({ activeApp: app }),
      )) {
        reachable.add(action.id);
      }
    }
    for (const entry of VIEW_ENTRIES) {
      expect(reachable).toContain(`view.${entry.view}`);
    }
  });

  it("runs panel header actions through the deferred runner", () => {
    const host = makeHost();
    const addMcp = buildPaletteActions(t, host).find(
      (a) => a.id === "action.addMcp",
    )!;
    addMcp.run();
    expect(host.runPanelAction).toHaveBeenCalledWith(
      "mcp",
      expect.any(Function),
    );
    const openAdd = vi.fn();
    const action = (host.runPanelAction as ReturnType<typeof vi.fn>).mock
      .calls[0][1];
    action({ mcpPanelRef: { current: { openAdd } } });
    expect(openAdd).toHaveBeenCalled();
  });
});

describe("CommandPalette (CCS-725)", () => {
  it("filters by typing and runs the selected command with Enter", async () => {
    const user = userEvent.setup();
    const host = makeHost();
    const onOpenChange = vi.fn();
    render(
      wrap(<CommandPalette open onOpenChange={onOpenChange} host={host} />),
    );

    const input = screen.getByRole("combobox");
    expect(input).toHaveFocus();
    await user.type(input, "codex");
    const palette = screen.getByTestId("command-palette");
    await waitFor(() =>
      expect(
        within(palette)
          .getAllByRole("option")
          .map((o) => o.getAttribute("data-action-id"))
          // Global search results (CCS-726) and individual settings
          // (CCS-736) follow the commands.
          .filter((id) => id && !id.startsWith("setting.")),
      ).toEqual(["app.codex"]),
    );
    await user.keyboard("{Enter}");
    expect(host.setActiveApp).toHaveBeenCalledWith("codex");
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("switches provider and moves the selection with the arrow keys", async () => {
    const user = userEvent.setup();
    const host = makeHost();
    render(wrap(<CommandPalette open onOpenChange={vi.fn()} host={host} />));
    await user.type(screen.getByRole("combobox"), "palette.switchProvider");
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(2));
    await user.keyboard("{ArrowDown}{Enter}");
    expect(host.switchProvider).toHaveBeenCalledWith(
      expect.objectContaining({ id: "b" }),
    );
  });

  it("lists profiles of the active scope and applies one", async () => {
    let applied: unknown;
    server.use(
      http.post("http://tauri.local/list_profiles", () =>
        HttpResponse.json({
          profiles: [
            {
              id: "p1",
              name: "Work",
              payload: {
                providers: {
                  claude: null,
                  "claude-desktop": null,
                  codex: null,
                },
                mcp: { claude: null, "claude-desktop": null, codex: null },
                skills: { claude: null, "claude-desktop": null, codex: null },
                prompts: { claude: null, "claude-desktop": null, codex: null },
              },
            },
          ],
          currentIds: { claude: null, claudeDesktop: null, codex: null },
        }),
      ),
      http.post("http://tauri.local/apply_profile", async ({ request }) => {
        applied = await request.json();
        return HttpResponse.json(true);
      }),
    );
    const user = userEvent.setup();
    render(
      wrap(<CommandPalette open onOpenChange={vi.fn()} host={makeHost()} />),
    );
    await user.type(screen.getByRole("combobox"), "Work");
    await waitFor(() =>
      expect(screen.getByRole("option").getAttribute("data-action-id")).toBe(
        "profile.p1",
      ),
    );
    await user.keyboard("{Enter}");
    await waitFor(() => expect(applied).toEqual({ id: "p1", scope: "claude" }));
  });

  it("shows an empty state", async () => {
    const user = userEvent.setup();
    render(
      wrap(<CommandPalette open onOpenChange={vi.fn()} host={makeHost()} />),
    );
    await user.type(screen.getByRole("combobox"), "zzzz-nothing");
    expect(await screen.findByText("palette.empty")).toBeInTheDocument();
  });
});
