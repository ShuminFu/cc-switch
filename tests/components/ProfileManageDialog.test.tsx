import type { ReactNode } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import i18n from "i18next";
import { http, HttpResponse } from "msw";
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";

import { ProfileManageDialog } from "@/components/profiles/ProfileManageDialog";
import en from "@/i18n/locales/en.json";
import type {
  Profile,
  ProfilePayload,
  ProfileSummaries,
} from "@/lib/api/profiles";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open: boolean; children: ReactNode }) =>
    open ? <div>{children}</div> : null,
  DialogContent: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
  DialogHeader: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
  DialogFooter: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
  DialogTitle: ({ children }: { children: ReactNode }) => <h2>{children}</h2>,
  DialogDescription: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
}));

const TAURI_ENDPOINT = "http://tauri.local";

const emptySlots = { claude: null, "claude-desktop": null, codex: null };
const payload: ProfilePayload = {
  providers: { ...emptySlots, claude: "provider-x" },
  mcp: { ...emptySlots, claude: ["m1", "m2", "m3", "gone"] },
  skills: { ...emptySlots, claude: ["s1", "s2"] },
  prompts: { ...emptySlots, claude: "pr1" },
};

const summaries: ProfileSummaries = {
  alpha: [
    {
      app: "claude",
      captured: true,
      provider: { id: "provider-x", name: "Provider X" },
      mcpCount: 3,
      mcpMissing: 1,
      skillsCount: 2,
      skillsMissing: 0,
      prompt: { id: "pr1", name: "My Prompt" },
    },
    {
      app: "claude-desktop",
      captured: false,
      provider: null,
      mcpCount: 0,
      mcpMissing: 0,
      skillsCount: 0,
      skillsMissing: 0,
      prompt: null,
    },
    {
      app: "codex",
      captured: true,
      provider: { id: "deleted-provider", name: null },
      mcpCount: 0,
      mcpMissing: 0,
      skillsCount: 0,
      skillsMissing: 2,
      prompt: { id: "deleted-prompt", name: null },
    },
  ],
};

let profiles: Profile[] = [];

const renderDialog = () =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProfileManageDialog isOpen onClose={vi.fn()} />
    </QueryClientProvider>,
  );

describe("ProfileManageDialog", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage("zh");
  });

  beforeEach(() => {
    profiles = [{ id: "alpha", name: "Alpha", payload }];
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles,
          currentIds: { claude: "alpha", claudeDesktop: null, codex: null },
        }),
      ),
      http.post(`${TAURI_ENDPOINT}/get_profile_summaries`, () =>
        HttpResponse.json(summaries),
      ),
    );
  });

  it("shows per-app summary lines with missing items in amber", async () => {
    renderDialog();

    const mcpMissing = await screen.findByText("(1 missing)");
    expect(mcpMissing).toHaveClass("text-amber-600");
    expect(mcpMissing.parentElement).toHaveTextContent(
      "Claude Code: Provider X · 3 MCP (1 missing) · 2 skill(s) · prompt: My Prompt",
    );

    const providerDeleted = screen.getByText("provider deleted");
    expect(providerDeleted).toHaveClass("text-amber-600");
    expect(providerDeleted.parentElement).toHaveTextContent(
      "Codex: provider deleted · 0 skill(s) (2 missing) · prompt deleted",
    );
    expect(screen.getByText("prompt deleted")).toHaveClass("text-amber-600");
    expect(screen.getByText("(2 missing)")).toHaveClass("text-amber-600");

    expect(
      screen.getByText("not captured yet").parentElement,
    ).toHaveTextContent("Claude Desktop: not captured yet");
  });

  it("duplicates with the localized copy name and starts renaming the copy", async () => {
    const duplicateRequests: unknown[] = [];
    let trayRefreshes = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/duplicate_profile`, async ({ request }) => {
        const body = (await request.json()) as { id: string; name: string };
        duplicateRequests.push(body);
        const created: Profile = { id: "alpha-copy", name: body.name, payload };
        profiles = [...profiles, created];
        return HttpResponse.json(created);
      }),
      http.post(`${TAURI_ENDPOINT}/update_tray_menu`, () => {
        trayRefreshes += 1;
        return HttpResponse.json(true);
      }),
    );

    renderDialog();
    await screen.findByText("Alpha");

    await userEvent.click(screen.getByTitle("Duplicate"));

    await waitFor(() =>
      expect(duplicateRequests).toEqual([
        { id: "alpha", name: "Alpha (copy)" },
      ]),
    );
    expect(await screen.findByDisplayValue("Alpha (copy)")).toBeInTheDocument();
    expect(screen.getByText("Alpha")).toBeInTheDocument();
    expect(trayRefreshes).toBe(1);
  });
});
