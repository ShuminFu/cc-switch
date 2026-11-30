import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactElement } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const settingsApi = vi.hoisted(() => ({
  getToolVersions: vi.fn(),
  openExternal: vi.fn(),
  checkUpdates: vi.fn(),
  installUpdateAndRestart: vi.fn(),
  probeToolInstallations: vi.fn(),
  runToolLifecycleAction: vi.fn(),
  cancelToolLifecycleAction: vi.fn(),
}));
const update = vi.hoisted(() => ({
  hasUpdate: false,
  updateInfo: null as null | { availableVersion: string },
  checkUpdate: vi.fn(),
  resetDismiss: vi.fn(),
  isChecking: false,
}));
const saveMutate = vi.hoisted(() => vi.fn());
const toast = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));

vi.mock("@/lib/api", () => ({ settingsApi }));
vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn(async () => "3.17.0"),
}));
vi.mock("@/contexts/UpdateContext", () => ({ useUpdate: () => update }));
vi.mock("@/hooks/useTauriEvent", () => ({ useTauriEvent: vi.fn() }));
vi.mock("@/lib/query", () => ({
  useSettingsQuery: () => ({
    data: { updateChannel: "stable", language: "en" },
  }),
  useSaveSettingsMutation: () => ({ mutate: saveMutate, isPending: false }),
}));
vi.mock("sonner", () => ({ toast }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { AboutSection } from "@/components/settings/AboutSection";

function renderWithClient(ui: ReactElement, client = new QueryClient()) {
  const result = render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
  return { ...result, client };
}

describe("AboutSection (INFRA-12)", () => {
  beforeEach(() => {
    Object.values(settingsApi).forEach((fn) => fn.mockReset());
    settingsApi.getToolVersions.mockResolvedValue([]);
    saveMutate.mockReset();
    toast.success.mockReset();
    toast.error.mockReset();
    update.hasUpdate = false;
    update.updateInfo = null;
    update.checkUpdate.mockReset();
    update.resetDismiss.mockReset();
  });

  it("shows the app version and saves the update channel", async () => {
    renderWithClient(<AboutSection isPortable={false} />);
    expect(await screen.findByText(/3\.17\.0/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("settings.updateChannel.label"), {
      target: { value: "beta" },
    });
    expect(saveMutate).toHaveBeenCalledWith(
      expect.objectContaining({ updateChannel: "beta", language: "en" }),
    );
  });

  it("opens the release notes for the current version", async () => {
    renderWithClient(<AboutSection isPortable={false} />);
    await screen.findByText(/3\.17\.0/);
    fireEvent.click(
      screen.getByRole("button", { name: /settings\.releaseNotes/ }),
    );
    await waitFor(() =>
      expect(settingsApi.openExternal).toHaveBeenCalledWith(
        "https://github.com/farion1231/cc-switch/releases/tag/v3.17.0",
      ),
    );
  });

  it("installs an available update and falls back to the updater on failure", async () => {
    update.hasUpdate = true;
    update.updateInfo = { availableVersion: "3.18.0" };
    settingsApi.installUpdateAndRestart.mockRejectedValue(
      new Error("bad signature"),
    );
    renderWithClient(<AboutSection isPortable={false} />);
    await screen.findByText(/3\.17\.0/);

    fireEvent.click(screen.getByRole("button", { name: "settings.updateTo" }));
    await waitFor(() =>
      expect(settingsApi.installUpdateAndRestart).toHaveBeenCalled(),
    );
    expect(update.resetDismiss).toHaveBeenCalled();
    await waitFor(() => expect(toast.error).toHaveBeenCalled());
    expect(settingsApi.checkUpdates).toHaveBeenCalled();
  });

  it("portable builds hand updates to the external updater", async () => {
    update.hasUpdate = true;
    update.updateInfo = { availableVersion: "3.18.0" };
    renderWithClient(<AboutSection isPortable />);
    await screen.findByText(/3\.17\.0/);

    fireEvent.click(screen.getByRole("button", { name: "settings.updateTo" }));
    await waitFor(() => expect(settingsApi.checkUpdates).toHaveBeenCalled());
    expect(settingsApi.installUpdateAndRestart).not.toHaveBeenCalled();
  });

  it("probes each tool once and reuses the cache across remounts (REF-03)", async () => {
    settingsApi.getToolVersions.mockImplementation(async (tools: string[]) =>
      tools.map((name) => ({
        name,
        version: "1.0.0",
        latest_version: "1.0.0",
        error: null,
        installed_but_broken: false,
        env_type: "linux",
        wsl_distro: null,
      })),
    );
    const client = new QueryClient();
    const first = renderWithClient(<AboutSection isPortable={false} />, client);
    await waitFor(() =>
      expect(settingsApi.getToolVersions).toHaveBeenCalledTimes(7),
    );
    // one probe per tool, each with a single tool name
    for (const [tools] of settingsApi.getToolVersions.mock.calls) {
      expect(tools).toHaveLength(1);
    }
    first.unmount();
    renderWithClient(<AboutSection isPortable={false} />, client);
    expect(await screen.findByText("3.17.0", { exact: false })).toBeTruthy();
    expect(settingsApi.getToolVersions).toHaveBeenCalledTimes(7);
  });

  it("manual refresh re-probes every tool even when cached", async () => {
    const client = new QueryClient();
    renderWithClient(<AboutSection isPortable={false} />, client);
    await waitFor(() =>
      expect(settingsApi.getToolVersions).toHaveBeenCalledTimes(7),
    );
    fireEvent.click(await screen.findByText("common.refresh"));
    await waitFor(() =>
      expect(settingsApi.getToolVersions).toHaveBeenCalledTimes(14),
    );
  });
});
