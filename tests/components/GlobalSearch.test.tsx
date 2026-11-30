import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import CommandPalette from "@/components/palette/CommandPalette";
import type { PaletteHost } from "@/components/palette/types";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI = "http://tauri.local";

beforeAll(() => {
  if (!Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = () => {};
  }
});

const makeHost = (): PaletteHost => ({
  activeApp: "claude",
  visibleApps: {
    claude: true,
    "claude-desktop": false,
    codex: true,
    gemini: false,
    grokbuild: false,
    opencode: false,
    openclaw: false,
    hermes: false,
  },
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
});

beforeEach(() => {
  server.use(
    http.post(`${TAURI}/get_prompts`, async ({ request }) => {
      const { app } = (await request.json()) as { app: string };
      return HttpResponse.json(
        app === "codex"
          ? {
              p1: {
                id: "p1",
                name: "Kestrel reviewer",
                content: "Review the kestrel service",
                enabled: true,
              },
            }
          : {},
      );
    }),
    http.post(`${TAURI}/get_installed_skills`, () =>
      HttpResponse.json([
        {
          id: "s1",
          name: "kestrel-docs",
          description: "Writes kestrel docs",
          directory: "kestrel-docs",
          apps: {},
          installedAt: 0,
          updatedAt: 0,
        },
      ]),
    ),
    http.post(`${TAURI}/get_mcp_servers`, () =>
      HttpResponse.json({
        m1: { id: "m1", name: "kestrel-mcp", server: {}, apps: {} },
      }),
    ),
    http.post(`${TAURI}/list_sessions`, () =>
      HttpResponse.json([
        {
          providerId: "codex",
          sessionId: "abc",
          title: "Kestrel migration",
          summary: "Moved kestrel to the new queue",
          projectDir: "/srv/kestrel",
          sourcePath: "/s/abc.jsonl",
        },
      ]),
    ),
    http.post(`${TAURI}/search_sessions`, () =>
      HttpResponse.json([
        {
          providerId: "claude",
          sessionId: "xyz",
          sourcePath: "/s/xyz.jsonl",
          snippet: "…the kestrel transcript mention…",
        },
      ]),
    ),
  );
});

const renderPalette = (host: PaletteHost) =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <CommandPalette open onOpenChange={vi.fn()} host={host} mode="search" />
    </QueryClientProvider>,
  );

describe("global search in the palette (CCS-726)", () => {
  it("shows typed result groups with a preview and merges transcript hits", async () => {
    const user = userEvent.setup();
    renderPalette(makeHost());
    await user.type(screen.getByRole("combobox"), "kestrel");

    const palette = screen.getByTestId("command-palette");
    await waitFor(() => {
      const types = new Set(
        within(palette)
          .getAllByRole("option")
          .map((o) => o.getAttribute("data-result-type")),
      );
      expect(types).toEqual(new Set(["session", "prompt", "skill", "mcp"]));
    });
    for (const heading of [
      "palette.searchGroups.session",
      "palette.searchGroups.prompt",
      "palette.searchGroups.skill",
      "palette.searchGroups.mcp",
    ]) {
      const headings = [
        ...palette.querySelectorAll("[cmdk-group-heading]"),
      ].map((el) => el.textContent);
      expect(headings).toContain(heading);
    }
    // Commands are hidden in search mode.
    expect(palette.querySelector("[data-action-id]")).not.toBeInTheDocument();

    // The backend FTS hit is merged into the session group.
    await waitFor(() =>
      expect(
        palette.querySelector('[data-result-id="claude:xyz:/s/xyz.jsonl"]'),
      ).toBeInTheDocument(),
    );

    // The highlighted result is previewed.
    const preview = await screen.findByTestId("search-preview");
    expect(preview).toHaveTextContent("Kestrel migration");
    expect(preview).toHaveTextContent("Moved kestrel to the new queue");
  });

  it("opens the chosen session from the keyboard", async () => {
    const user = userEvent.setup();
    const host = makeHost();
    renderPalette(host);
    await user.type(screen.getByRole("combobox"), "migration");
    await waitFor(() =>
      expect(screen.getAllByRole("option")[0]).toHaveAttribute(
        "data-result-type",
        "session",
      ),
    );
    await user.keyboard("{Enter}");
    expect(host.openSession).toHaveBeenCalledWith(
      "codex:abc:/s/abc.jsonl",
      "codex",
    );
  });

  it("finds providers of every visible app", async () => {
    const user = userEvent.setup();
    const host = makeHost();
    renderPalette(host);
    await user.type(screen.getByRole("combobox"), "Codex Default");
    await waitFor(() =>
      expect(screen.getAllByRole("option")[0]).toHaveAttribute(
        "data-result-id",
        "codex:codex-1",
      ),
    );
    await user.keyboard("{Enter}");
    expect(host.setActiveApp).toHaveBeenCalledWith("codex");
    expect(host.navigate).toHaveBeenCalledWith("providers");
  });
});
