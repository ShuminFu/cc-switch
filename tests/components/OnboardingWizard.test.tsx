import { Suspense } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import OnboardingWizard from "@/components/onboarding/OnboardingWizard";
import { ONBOARDING_STORAGE_KEY } from "@/components/onboarding/onboardingState";
import { ThemeProvider } from "@/components/theme-provider";
import { buildPaletteActions } from "@/components/palette/paletteActions";
import { server } from "../msw/server";
import { getProviders, getSettings, setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";
import { seriousAxeViolations } from "../utils/axe";

vi.mock("@/components/UpdateBadge", () => ({ UpdateBadge: () => null }));

const TAURI = "http://tauri.local";

beforeEach(() => {
  localStorage.removeItem(ONBOARDING_STORAGE_KEY);
  setSettings({ firstRunNoticeConfirmed: undefined });
  server.use(
    http.post(`${TAURI}/get_tool_versions`, () =>
      HttpResponse.json([
        {
          name: "claude",
          version: "2.0.1",
          latest_version: "2.0.1",
          error: null,
          installed_but_broken: false,
          env_type: "linux",
          wsl_distro: null,
        },
        {
          name: "codex",
          version: null,
          latest_version: null,
          error: "not found",
          installed_but_broken: false,
          env_type: "linux",
          wsl_distro: null,
        },
      ]),
    ),
    http.post(`${TAURI}/stream_check_provider`, () =>
      HttpResponse.json({
        status: "operational",
        success: true,
        message: "ok",
        responseTimeMs: 123,
        testedAt: 0,
        retryCount: 0,
      }),
    ),
    http.post(`${TAURI}/start_proxy_server`, () =>
      HttpResponse.json({ address: "127.0.0.1", port: 15721 }),
    ),
  );
});

afterEach(() => {
  localStorage.removeItem(ONBOARDING_STORAGE_KEY);
});

const renderWizard = (onClose = vi.fn()) => {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <OnboardingWizard open onClose={onClose} />
    </QueryClientProvider>,
  );
  return onClose;
};

const title = () =>
  screen.getByRole("dialog").querySelector("h2")?.textContent ?? "";

describe("onboarding wizard (CCS-730)", { timeout: 20000 }, () => {
  it("runs detect, import, preset, proxy and test steps and finishes", async () => {
    const user = userEvent.setup();
    const onClose = renderWizard();
    expect(title()).toContain("firstRunNotice.title");
    expect(await seriousAxeViolations()).toEqual([]);

    // Welcome → start
    screen.getByRole("button", { name: "onboarding.start" }).focus();
    await user.keyboard("{Enter}");

    // Detect: claude installed, codex missing.
    expect(title()).toContain("onboarding.steps.detect.title");
    await waitFor(() =>
      expect(
        document.querySelector('[data-tool="claude"]')?.textContent,
      ).toContain("onboarding.detect.installed"),
    );
    expect(
      document.querySelector('[data-tool="codex"]')?.textContent,
    ).toContain("onboarding.detect.notFound");
    expect(await seriousAxeViolations()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "onboarding.next" }));

    // Import the Claude config.
    expect(title()).toContain("onboarding.steps.import.title");
    await user.click(
      screen.getAllByRole("button", { name: "onboarding.import.action" })[0],
    );
    expect(
      await screen.findByText("onboarding.import.imported"),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "onboarding.next" }));

    // Preset + key.
    expect(title()).toContain("onboarding.steps.preset.title");
    expect(await seriousAxeViolations()).toEqual([]);
    const before = Object.keys(getProviders("claude")).length;
    await user.type(
      screen.getByLabelText("onboarding.preset.apiKey"),
      "sk-test-123",
    );
    await user.click(
      screen.getByRole("button", { name: "onboarding.preset.add" }),
    );
    expect(
      await screen.findByText("onboarding.preset.added"),
    ).toBeInTheDocument();
    const added = Object.values(getProviders("claude"));
    expect(added.length).toBe(before + 1);
    const created = added.find((p) =>
      JSON.stringify(p.settingsConfig).includes("sk-test-123"),
    );
    expect(created).toBeDefined();
    await user.click(screen.getByRole("button", { name: "onboarding.next" }));

    // Optional proxy.
    expect(title()).toContain("onboarding.steps.proxy.title");
    await user.click(
      screen.getByRole("switch", { name: "onboarding.proxy.enable" }),
    );
    await waitFor(() => expect(getSettings().enableLocalProxy).toBe(true));
    await user.click(
      await screen.findByRole("button", { name: "onboarding.proxy.start" }),
    );
    expect(
      await screen.findByText("onboarding.proxy.started"),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "onboarding.next" }));

    // Test request with result.
    expect(title()).toContain("onboarding.steps.test.title");
    await user.click(
      screen.getByRole("button", { name: "onboarding.test.run" }),
    );
    expect(
      await screen.findByText("onboarding.test.success"),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "onboarding.next" }));

    expect(title()).toContain("onboarding.steps.done.title");
    await user.click(screen.getByRole("button", { name: "onboarding.finish" }));
    await waitFor(() => expect(onClose).toHaveBeenCalledWith("done"));
    expect(getSettings().firstRunNoticeConfirmed).toBe(true);
    expect(localStorage.getItem(ONBOARDING_STORAGE_KEY)).toBeNull();
  });

  it("requires no step: every step can be skipped", async () => {
    const user = userEvent.setup();
    const onClose = renderWizard();
    await user.click(screen.getByRole("button", { name: "onboarding.start" }));
    for (const step of ["detect", "import", "preset", "proxy", "test"]) {
      expect(title()).toContain(`onboarding.steps.${step}.title`);
      await user.click(
        screen.getByRole("button", { name: "onboarding.skipStep" }),
      );
    }
    expect(title()).toContain("onboarding.steps.done.title");
    await user.click(screen.getByRole("button", { name: "onboarding.finish" }));
    await waitFor(() => expect(onClose).toHaveBeenCalledWith("done"));
  });

  it("resumes at the same step after Finish later", async () => {
    const user = userEvent.setup();
    const onClose = renderWizard();
    await user.click(screen.getByRole("button", { name: "onboarding.start" }));
    await user.click(screen.getByRole("button", { name: "onboarding.next" }));
    await user.click(screen.getByRole("button", { name: "onboarding.next" }));
    expect(title()).toContain("onboarding.steps.preset.title");
    await user.click(
      screen.getByRole("button", { name: "onboarding.finishLater" }),
    );
    expect(onClose).toHaveBeenCalledWith("later");
    // Not acknowledged: the wizard comes back on the next start.
    expect(getSettings().firstRunNoticeConfirmed).not.toBe(true);

    cleanup();
    renderWizard();
    expect(title()).toContain("onboarding.steps.preset.title");
  });

  it("dismisses permanently with Got it on the welcome step", async () => {
    const user = userEvent.setup();
    const onClose = renderWizard();
    await user.click(
      screen.getByRole("button", { name: "firstRunNotice.confirm" }),
    );
    await waitFor(() => expect(onClose).toHaveBeenCalledWith("skip"));
    expect(getSettings().firstRunNoticeConfirmed).toBe(true);
  });

  it("opens on first run in the app and closes with Got it", async () => {
    localStorage.setItem("cc-switch-last-view", "providers");
    const user = userEvent.setup();
    const { default: App } = await import("@/App");
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ThemeProvider>
          <Suspense fallback={null}>
            <App />
          </Suspense>
        </ThemeProvider>
      </QueryClientProvider>,
    );
    const confirm = await screen.findByRole(
      "button",
      { name: "firstRunNotice.confirm" },
      { timeout: 8000 },
    );
    await user.click(confirm);
    await waitFor(() =>
      expect(screen.queryByTestId("onboarding-wizard")).not.toBeInTheDocument(),
    );
    expect(getSettings().firstRunNoticeConfirmed).toBe(true);
  });
});

describe("re-opening the wizard (CCS-730)", () => {
  it("is offered in the command palette", () => {
    const openOnboarding = vi.fn();
    const actions = buildPaletteActions(
      ((key: string) => key) as never,
      {
        activeApp: "claude",
        visibleApps: {},
        currentView: "providers",
        hasSkillsSupport: false,
        hasSessionSupport: false,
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
        openOnboarding,
      } as never,
    );
    actions.find((a) => a.id === "help.onboarding")!.run();
    expect(openOnboarding).toHaveBeenCalled();
  });
});
