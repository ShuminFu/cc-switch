/**
 * CCS-613: behaviour of the About section, pinned before the split into
 * UpdateCard / ToolVersionsCard / installCommands.
 */
import type { ReactNode } from "react";
import { LazyMotion, domAnimation } from "framer-motion";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AboutSection } from "@/components/settings/AboutSection";
import { settingsApi } from "@/lib/api";
import type { ToolInstallationReport } from "@/lib/api/settings";

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

const copyTextMock = vi.hoisted(() => vi.fn());
vi.mock("@/lib/clipboard", () => ({ copyText: copyTextMock }));

const getVersionMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/app", () => ({ getVersion: getVersionMock }));

vi.mock("@/components/settings/UpdateChannelSelect", () => ({
  UpdateChannelSelect: () => <div data-testid="channel-select" />,
}));

const updateState = vi.hoisted(() => ({
  hasUpdate: false,
  updateInfo: null as null | { availableVersion: string; notes?: string },
  isChecking: false,
  checkUpdate: vi.fn(),
  resetDismiss: vi.fn(),
}));
vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => updateState,
}));

type ToolVersion = Awaited<
  ReturnType<typeof settingsApi.getToolVersions>
>[number];

const tool = (name: string, patch: Partial<ToolVersion> = {}): ToolVersion => ({
  name,
  version: "1.0.0",
  latest_version: "1.0.0",
  error: null,
  installed_but_broken: false,
  env_type: "linux",
  wsl_distro: null,
  ...patch,
});

let toolTable: Record<string, ToolVersion>;
let now = Date.now();

function mockTools() {
  return vi
    .spyOn(settingsApi, "getToolVersions")
    .mockImplementation(async (tools) =>
      (tools ?? Object.keys(toolTable)).map(
        (name) => toolTable[name] ?? tool(name),
      ),
    );
}

function renderAbout(client = new QueryClient(), isPortable = false) {
  const wrapper = ({ children }: { children: ReactNode }) => (
    // The app renders motion components inside LazyMotion (CCS-1102).
    <LazyMotion features={domAnimation}>
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    </LazyMotion>
  );
  return {
    client,
    ...render(<AboutSection isPortable={isPortable} />, { wrapper }),
  };
}

/** The card of one tool, found by its display name. */
function card(displayName: string): HTMLElement {
  const label = screen.getByText(displayName, { selector: "div" });
  return label.closest(".min-h-\\[150px\\]") as HTMLElement;
}

beforeEach(() => {
  // Each test starts past the version cache TTL of the previous one.
  now += 60 * 60 * 1000;
  vi.spyOn(Date, "now").mockImplementation(() => now);
  getVersionMock.mockResolvedValue("3.17.0");
  copyTextMock.mockResolvedValue(undefined);
  updateState.hasUpdate = false;
  updateState.updateInfo = null;
  updateState.isChecking = false;
  updateState.checkUpdate.mockResolvedValue(false);
  toolTable = {
    claude: tool("claude", { version: "1.0.0", latest_version: "1.1.0" }),
    codex: tool("codex", { version: null, latest_version: "0.9.0" }),
    gemini: tool("gemini"),
    grok: tool("grok"),
    opencode: tool("opencode"),
    openclaw: tool("openclaw", {
      version: null,
      installed_but_broken: true,
      error: "node too old",
    }),
    hermes: tool("hermes", { env_type: "wsl", wsl_distro: "Ubuntu" }),
  };
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("AboutSection (CCS-613)", () => {
  it("shows the app version and the state of every tool", async () => {
    const versions = mockTools();
    renderAbout();

    expect(await screen.findByText("v3.17.0")).toBeInTheDocument();
    await waitFor(() =>
      expect(within(card("Claude Code")).getByText("1.0.0")).toBeVisible(),
    );
    expect(versions).toHaveBeenCalledTimes(7);

    const claude = card("Claude Code");
    expect(
      within(claude).getByText("settings.updateAvailableShort"),
    ).toBeInTheDocument();
    expect(
      within(claude).getByRole("button", { name: "settings.toolUpdate" }),
    ).toBeEnabled();

    const codex = card("Codex");
    expect(within(codex).getByText("common.notInstalled")).toBeInTheDocument();
    expect(
      within(codex).getByRole("button", { name: "settings.toolInstall" }),
    ).toBeEnabled();

    const openclaw = card("OpenClaw");
    expect(
      within(openclaw).getByText("settings.installedNotRunnable"),
    ).toBeInTheDocument();
    expect(
      within(openclaw).getByText("settings.toolCheckEnv"),
    ).toBeInTheDocument();
    expect(within(openclaw).queryByRole("button")).not.toBeInTheDocument();

    const gemini = card("Gemini CLI");
    expect(within(gemini).getByText("settings.toolReady")).toBeInTheDocument();

    // WSL tools get the shell / flag selectors and the distro badge.
    const hermes = card("Hermes");
    expect(hermes).toHaveTextContent("Ubuntu");
    expect(within(hermes).getAllByRole("combobox")).toHaveLength(2);

    expect(
      screen.getByRole("button", { name: "settings.updateAllTools" }),
    ).toBeEnabled();
  });

  it("falls back to unknown when the app version cannot be read", async () => {
    mockTools();
    getVersionMock.mockRejectedValue(new Error("no app"));
    renderAbout();
    expect(await screen.findByText("vcommon.unknown")).toBeInTheDocument();
  });

  it("reuses fresh tool versions when remounted and re-probes on refresh", async () => {
    const versions = mockTools();
    const { client, unmount } = renderAbout();
    await waitFor(() =>
      expect(within(card("Claude Code")).getByText("1.0.0")).toBeVisible(),
    );
    expect(versions).toHaveBeenCalledTimes(7);
    unmount();

    renderAbout(client);
    await waitFor(() =>
      expect(within(card("Claude Code")).getByText("1.0.0")).toBeVisible(),
    );
    expect(versions).toHaveBeenCalledTimes(7);

    fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));
    await waitFor(() => expect(versions).toHaveBeenCalledTimes(14));
  });

  it("installs a missing tool, refreshes it and reports success", async () => {
    mockTools();
    const run = vi
      .spyOn(settingsApi, "runToolLifecycleAction")
      .mockImplementation(async () => {
        toolTable.codex = tool("codex", {
          version: "0.9.0",
          latest_version: "0.9.0",
        });
      });
    const probe = vi.spyOn(settingsApi, "probeToolInstallations");
    renderAbout();

    const codex = await waitFor(() => {
      const c = card("Codex");
      expect(
        within(c).getByRole("button", { name: "settings.toolInstall" }),
      ).toBeEnabled();
      return c;
    });
    fireEvent.click(
      within(codex).getByRole("button", { name: "settings.toolInstall" }),
    );

    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.toolActionDone",
        {
          closeButton: true,
        },
      ),
    );
    expect(run).toHaveBeenCalledWith(["codex"], "install", {});
    expect(probe).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(
        within(card("Codex")).getByText("0.9.0", { selector: "span[title]" }),
      ).toBeInTheDocument(),
    );
  });

  it("warns when an update leaves the version unchanged", async () => {
    mockTools();
    vi.spyOn(settingsApi, "runToolLifecycleAction").mockResolvedValue();
    vi.spyOn(settingsApi, "probeToolInstallations").mockResolvedValue([]);
    renderAbout();

    const claude = await waitFor(() => {
      const c = card("Claude Code");
      expect(
        within(c).getByRole("button", { name: "settings.toolUpdate" }),
      ).toBeEnabled();
      return c;
    });
    fireEvent.click(
      within(claude).getByRole("button", { name: "settings.toolUpdate" }),
    );

    await waitFor(() =>
      expect(toastMock.warning).toHaveBeenCalledWith(
        "settings.toolActionVersionUnchangedTitle",
        expect.objectContaining({
          description: "settings.toolActionVersionUnchanged",
        }),
      ),
    );
  });

  it("reports a failing tool action as an error", async () => {
    mockTools();
    vi.spyOn(settingsApi, "runToolLifecycleAction").mockRejectedValue(
      new Error("npm exploded"),
    );
    renderAbout();

    const codex = await waitFor(() => {
      const c = card("Codex");
      expect(
        within(c).getByRole("button", { name: "settings.toolInstall" }),
      ).toBeEnabled();
      return c;
    });
    fireEvent.click(
      within(codex).getByRole("button", { name: "settings.toolInstall" }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.toolActionFailed",
        {
          description: "npm exploded",
          closeButton: true,
        },
      ),
    );
  });

  it("asks for confirmation before updating a tool installed twice", async () => {
    mockTools();
    const run = vi
      .spyOn(settingsApi, "runToolLifecycleAction")
      .mockResolvedValue();
    const report: ToolInstallationReport = {
      tool: "claude",
      installs: [
        {
          path: "/usr/bin/claude",
          version: "1.0.0",
          runnable: true,
          error: null,
          source: "npm",
          is_path_default: true,
        },
        {
          path: "/opt/claude",
          version: "0.5.0",
          runnable: true,
          error: null,
          source: "native",
          is_path_default: false,
        },
      ],
      is_conflict: true,
      needs_confirmation: true,
      command: "npm i -g claude",
      anchored: true,
    };
    vi.spyOn(settingsApi, "probeToolInstallations").mockResolvedValue([report]);
    renderAbout();

    const claude = await waitFor(() => {
      const c = card("Claude Code");
      expect(
        within(c).getByRole("button", { name: "settings.toolUpdate" }),
      ).toBeEnabled();
      return c;
    });
    fireEvent.click(
      within(claude).getByRole("button", { name: "settings.toolUpdate" }),
    );

    const dialog = await screen.findByRole("dialog");
    expect(run).not.toHaveBeenCalled();
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "settings.toolUpgradeConfirmBtn",
      }),
    );
    await waitFor(() =>
      expect(run).toHaveBeenCalledWith(["claude"], "update", {}),
    );
  });

  it("diagnoses all tools and lists conflicting installs", async () => {
    mockTools();
    const probe = vi
      .spyOn(settingsApi, "probeToolInstallations")
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([
        {
          tool: "gemini",
          installs: [
            {
              path: "/a/gemini",
              version: "1.0.0",
              runnable: true,
              error: null,
              source: "npm",
              is_path_default: true,
            },
            {
              path: "/b/gemini",
              version: "0.1.0",
              runnable: true,
              error: null,
              source: "brew",
              is_path_default: false,
            },
          ],
          is_conflict: true,
          needs_confirmation: true,
          command: "",
          anchored: false,
        },
      ]);
    renderAbout();

    const diagnose = await screen.findByRole("button", {
      name: "settings.toolDiagnose",
    });
    await waitFor(() => expect(diagnose).toBeEnabled());
    fireEvent.click(diagnose);
    await waitFor(() =>
      expect(toastMock.info).toHaveBeenCalledWith(
        "settings.toolDiagnoseNoConflict",
        { closeButton: true },
      ),
    );
    expect(probe).toHaveBeenCalledWith([
      "claude",
      "codex",
      "gemini",
      "grok",
      "opencode",
      "openclaw",
      "hermes",
    ]);

    fireEvent.click(
      screen.getByRole("button", { name: "settings.toolDiagnose" }),
    );
    const gemini = card("Gemini CLI");
    expect(
      await within(gemini).findByText("settings.toolConflictTitle"),
    ).toBeInTheDocument();
    expect(gemini).toHaveTextContent("/b/gemini");
  });

  it("toggles and copies the manual install commands", async () => {
    mockTools();
    renderAbout();

    const toggle = screen.getByRole("button", {
      name: "settings.manualInstallCommands",
    });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(
      screen.getByText(/npm i -g @openai\/codex@latest/),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.copy" }));
    await waitFor(() =>
      expect(copyTextMock).toHaveBeenCalledWith(
        expect.stringContaining("# Hermes"),
      ),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.installCommandsCopied",
        { closeButton: true },
      ),
    );
  });

  it("checks for updates and reports up to date", async () => {
    mockTools();
    renderAbout();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.checkForUpdates" }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith("settings.upToDate", {
        closeButton: true,
      }),
    );
    expect(updateState.checkUpdate).toHaveBeenCalled();
  });

  it("installs an available update and opens release notes for it", async () => {
    mockTools();
    updateState.hasUpdate = true;
    updateState.updateInfo = { availableVersion: "3.18.0", notes: "Notes" };
    const install = vi
      .spyOn(settingsApi, "installUpdateAndRestart")
      .mockResolvedValue(true);
    const open = vi.spyOn(settingsApi, "openExternal").mockResolvedValue();
    renderAbout();

    expect(screen.getByText("settings.updateAvailable")).toBeInTheDocument();
    expect(screen.getByText("Notes")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "settings.updateTo" }));
    await waitFor(() => expect(install).toHaveBeenCalled());
    expect(updateState.resetDismiss).toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", { name: "settings.releaseNotes" }),
    );
    await waitFor(() =>
      expect(open).toHaveBeenCalledWith(
        "https://github.com/farion1231/cc-switch/releases/tag/v3.18.0",
      ),
    );
  });

  it("hands portable builds to the external updater", async () => {
    mockTools();
    updateState.hasUpdate = true;
    updateState.updateInfo = { availableVersion: "3.18.0" };
    const check = vi
      .spyOn(settingsApi, "checkUpdates")
      .mockResolvedValue(undefined);
    const install = vi.spyOn(settingsApi, "installUpdateAndRestart");
    renderAbout(new QueryClient(), true);

    expect(screen.getByText("settings.portableMode")).toBeInTheDocument();
    expect(screen.queryByTestId("channel-select")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "settings.updateTo" }));
    await waitFor(() => expect(check).toHaveBeenCalled());
    expect(install).not.toHaveBeenCalled();
  });
});
