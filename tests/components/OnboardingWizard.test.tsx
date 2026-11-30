import { describe, expect, it, vi, beforeEach } from "vitest";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import {
  OnboardingWizard,
  openOnboarding,
} from "@/components/ux/OnboardingWizard";
import { ThemeProvider } from "@/components/theme-provider";
import { server } from "../msw/server";
import { getSettings, setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";
import { expectNoSeriousA11yViolations } from "../utils/axe";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  }),
}));

// jsdom lacks matchMedia (ThemeProvider uses it).
window.matchMedia ??= ((query: string) => ({
  matches: false,
  media: query,
  onchange: null,
  addEventListener: () => undefined,
  removeEventListener: () => undefined,
  addListener: () => undefined,
  removeListener: () => undefined,
  dispatchEvent: () => false,
})) as unknown as typeof window.matchMedia;

function renderWizard() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ThemeProvider>
        <OnboardingWizard />
      </ThemeProvider>
    </QueryClientProvider>,
  );
}

const candidates = [
  {
    key: "claude|https://relay|abc",
    app: "claude",
    source: "env",
    name: "Claude (Environment)",
    baseUrl: "https://relay",
    apiKeyMasked: "sk-a••••6789",
    model: null,
    duplicateOf: null,
  },
  {
    key: "gemini||def",
    app: "gemini",
    source: "/p/.env",
    name: "Gemini (.env)",
    baseUrl: null,
    apiKeyMasked: "••••",
    model: null,
    duplicateOf: "existing",
  },
];

describe("UX-02 onboarding wizard", () => {
  const hosts = new Set<string>();
  beforeEach(() => {
    hosts.clear();
    server.events.removeAllListeners();
    server.events.on("request:start", ({ request }) => {
      hosts.add(new URL(request.url).host);
    });
  });

  it("opens on first run, walks every step offline and imports selected providers", async () => {
    setSettings({ firstRunNoticeConfirmed: undefined });
    const applied: unknown[] = [];
    server.use(
      http.post("http://tauri.local/detect_installed_clis", () =>
        HttpResponse.json([
          {
            app: "claude",
            binaryPath: "/usr/bin/claude",
            configDirExists: true,
            providerCount: 1,
          },
          {
            app: "codex",
            binaryPath: null,
            configDirExists: true,
            providerCount: 0,
          },
        ]),
      ),
      http.post("http://tauri.local/scan_import_candidates", () =>
        HttpResponse.json(candidates),
      ),
      http.post(
        "http://tauri.local/apply_import_candidates",
        async ({ request }) => {
          applied.push(await request.json());
          return HttpResponse.json({
            created: ["import-claude-1"],
            skipped: [],
          });
        },
      ),
      http.post("http://tauri.local/get_secure_storage_status", () =>
        HttpResponse.json({ enabled: false, available: true, reason: null }),
      ),
    );
    renderWizard();

    await screen.findByRole("dialog");
    expect(screen.getByText("ux.onboarding.welcome.title")).toBeInTheDocument();
    await expectNoSeriousA11yViolations();

    fireEvent.click(screen.getByRole("button", { name: "common.next" }));
    await screen.findByText("apps.codex");
    expect(screen.getAllByText(/ux.onboarding.clis.installed/)).toHaveLength(1);
    expect(
      screen.getByRole("button", { name: "ux.onboarding.clis.importLive" }),
    ).toBeInTheDocument();
    await expectNoSeriousA11yViolations();

    fireEvent.click(screen.getByRole("button", { name: "common.next" }));
    await screen.findByText("Claude (Environment) — apps.claude");
    const boxes = screen.getAllByRole("checkbox");
    expect(boxes[0]).toHaveAttribute("data-state", "checked");
    // A duplicate cannot be selected.
    expect(boxes[1]).toBeDisabled();
    await expectNoSeriousA11yViolations();
    fireEvent.click(
      screen.getByRole("button", {
        name: "ux.onboarding.import.importSelected",
      }),
    );
    await waitFor(() =>
      expect(applied).toEqual([
        { keys: ["claude|https://relay|abc"], envFiles: [] },
      ]),
    );

    fireEvent.click(screen.getByRole("button", { name: "common.next" }));
    await screen.findByRole("switch");
    // `common.done` is translated by the legacy zh fixture.
    fireEvent.click(screen.getByRole("button", { name: "完成" }));
    await waitFor(() =>
      expect(getSettings().firstRunNoticeConfirmed).toBe(true),
    );

    // Everything went through local IPC: no network host was contacted.
    expect([...hosts]).toEqual(["tauri.local"]);
  });

  it("can be skipped, and re-run from Settings", async () => {
    setSettings({ firstRunNoticeConfirmed: undefined });
    renderWizard();
    await screen.findByRole("dialog");
    fireEvent.click(screen.getByRole("button", { name: "ux.onboarding.skip" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() =>
      expect(getSettings().firstRunNoticeConfirmed).toBe(true),
    );

    act(() => openOnboarding());
    await screen.findByRole("dialog");
    expect(screen.getByText("ux.onboarding.welcome.title")).toBeInTheDocument();
  });

  it("stays closed for existing users", async () => {
    setSettings({ firstRunNoticeConfirmed: true });
    renderWizard();
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
