import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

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
    render(<AboutSection isPortable={false} />);
    expect(await screen.findByText(/3\.17\.0/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("settings.updateChannel.label"), {
      target: { value: "beta" },
    });
    expect(saveMutate).toHaveBeenCalledWith(
      expect.objectContaining({ updateChannel: "beta", language: "en" }),
    );
  });

  it("opens the release notes for the current version", async () => {
    render(<AboutSection isPortable={false} />);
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
    render(<AboutSection isPortable={false} />);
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
    render(<AboutSection isPortable />);
    await screen.findByText(/3\.17\.0/);

    fireEvent.click(screen.getByRole("button", { name: "settings.updateTo" }));
    await waitFor(() => expect(settingsApi.checkUpdates).toHaveBeenCalled());
    expect(settingsApi.installUpdateAndRestart).not.toHaveBeenCalled();
  });
});
