import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AboutSection } from "@/components/settings/AboutSection";
import { createTestQueryClient } from "../utils/testQueryClient";

const i18nMock = vi.hoisted(() => {
  const value = {
    t: (key: string, opts?: Record<string, unknown>) =>
      opts?.version ? `${key}:${opts.version}` : key,
    i18n: { language: "en" },
  };
  return { useTranslation: () => value };
});
vi.mock("react-i18next", () => i18nMock);

const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("@/lib/toast", () => ({ toast: toastMock }));

const settingsApi = vi.hoisted(() => ({
  openExternal: vi.fn(),
  checkUpdates: vi.fn(),
  installUpdateAndRestart: vi.fn(),
}));
vi.mock("@/lib/api", () => ({ settingsApi }));

const update = vi.hoisted(() => ({
  hasUpdate: false,
  updateInfo: null as null | { availableVersion: string },
  checkUpdate: vi.fn(),
  resetDismiss: vi.fn(),
  isChecking: false,
}));
vi.mock("@/contexts/UpdateContext", () => ({ useUpdate: () => update }));

vi.mock("@tauri-apps/api/app", () => ({ getVersion: async () => "3.17.0" }));
vi.mock("@/components/settings/UpdateChannelSettings", () => ({
  UpdateChannelSettings: () => <div data-testid="channel" />,
}));
vi.mock("@/components/settings/about/ToolManager", () => ({
  ToolManager: () => <div data-testid="tools" />,
}));
vi.mock("@/components/settings/about/ManualInstallCommands", () => ({
  ManualInstallCommands: () => <div data-testid="manual" />,
}));
vi.mock("framer-motion", () => ({
  motion: {
    section: ({
      children,
      className,
    }: {
      children: ReactNode;
      className?: string;
    }) => <section className={className}>{children}</section>,
    div: ({
      children,
      className,
    }: {
      children: ReactNode;
      className?: string;
    }) => <div className={className}>{children}</div>,
  },
}));

const renderAbout = (isPortable = false) =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <AboutSection isPortable={isPortable} />
    </QueryClientProvider>,
  );

describe("AboutSection", () => {
  beforeEach(() => {
    update.hasUpdate = false;
    update.updateInfo = null;
  });

  it("shows the version and opens project links", async () => {
    renderAbout(true);
    expect(await screen.findByText(/3\.17\.0/)).toBeInTheDocument();
    expect(screen.getByText("settings.portableMode")).toBeInTheDocument();
    fireEvent.click(screen.getByText("settings.officialWebsite"));
    fireEvent.click(screen.getByText("settings.github"));
    fireEvent.click(screen.getByText("settings.releaseNotes"));
    await waitFor(() =>
      expect(settingsApi.openExternal).toHaveBeenCalledWith(
        "https://github.com/farion1231/cc-switch/releases/tag/v3.17.0",
      ),
    );
    expect(settingsApi.openExternal).toHaveBeenCalledWith(
      "https://ccswitch.io",
    );
  });

  it("reports when already up to date, or a failed check", async () => {
    update.checkUpdate.mockResolvedValueOnce(false);
    renderAbout();
    fireEvent.click(screen.getByText("settings.checkForUpdates"));
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith("settings.upToDate", {
        closeButton: true,
      }),
    );
    update.checkUpdate.mockRejectedValueOnce(new Error("offline"));
    fireEvent.click(screen.getByText("settings.checkForUpdates"));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.checkUpdateFailed",
      ),
    );
  });

  it("installs an available update", async () => {
    update.hasUpdate = true;
    update.updateInfo = { availableVersion: "3.18.0" };
    settingsApi.installUpdateAndRestart.mockResolvedValueOnce(false);
    renderAbout();
    fireEvent.click(screen.getAllByText(/settings.updateTo/)[0]);
    await waitFor(() => expect(update.resetDismiss).toHaveBeenCalled());
    expect(toastMock.success).toHaveBeenCalledWith("settings.upToDate", {
      closeButton: true,
    });
    fireEvent.click(screen.getByText("settings.releaseNotes"));
    await waitFor(() =>
      expect(settingsApi.openExternal).toHaveBeenCalledWith(
        "https://github.com/farion1231/cc-switch/releases/tag/v3.18.0",
      ),
    );
  });

  it("falls back to the updater when installing fails", async () => {
    update.hasUpdate = true;
    update.updateInfo = { availableVersion: "v3.18.0" };
    settingsApi.installUpdateAndRestart.mockRejectedValueOnce(new Error("sig"));
    settingsApi.checkUpdates.mockRejectedValueOnce(new Error("also broken"));
    renderAbout();
    fireEvent.click(screen.getAllByText(/settings.updateTo/)[0]);
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.updateFailed",
        expect.objectContaining({ description: "sig" }),
      ),
    );
    expect(settingsApi.checkUpdates).toHaveBeenCalled();
  });

  it("portable builds open the updater page instead", async () => {
    update.hasUpdate = true;
    update.updateInfo = { availableVersion: "3.18.0" };
    renderAbout(true);
    fireEvent.click(screen.getAllByText(/settings.updateTo/)[0]);
    await waitFor(() => expect(settingsApi.checkUpdates).toHaveBeenCalled());
    expect(settingsApi.installUpdateAndRestart).not.toHaveBeenCalled();
  });

  it("reports a failure to open release notes", async () => {
    settingsApi.openExternal.mockRejectedValueOnce(new Error("no browser"));
    renderAbout();
    await screen.findByText(/3\.17\.0/);
    fireEvent.click(screen.getByText("settings.releaseNotes"));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.openReleaseNotesFailed",
      ),
    );
  });
});
