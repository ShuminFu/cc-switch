import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DatabaseUpgrade } from "@/components/DatabaseUpgrade";
import { emitTauriEvent } from "../msw/tauriMocks";

const { systemApiMock, settingsApiMock, exitMock, reportErrorMock } =
  vi.hoisted(() => ({
    systemApiMock: { checkAppUpdateAvailable: vi.fn() },
    settingsApiMock: {
      installUpdateAndRestart: vi.fn(),
      openAppConfigFolder: vi.fn(),
      openExternal: vi.fn(),
    },
    exitMock: vi.fn(),
    reportErrorMock: vi.fn(),
  }));

vi.mock("@/lib/api/system", () => ({ systemApi: systemApiMock }));
vi.mock("@/lib/api/settings", () => ({ settingsApi: settingsApiMock }));
vi.mock("@tauri-apps/plugin-process", () => ({ exit: exitMock }));
vi.mock("@/lib/log", () => ({ reportError: reportErrorMock }));

const payload = {
  path: "/home/u/.cc-switch/cc-switch.db",
  error: "database schema v14 is newer than supported v12",
  db_version: 14,
  supported_version: 12,
};

const button = (name: string) => screen.getByRole("button", { name });

describe("DatabaseUpgrade (QA-09)", () => {
  beforeEach(() => {
    systemApiMock.checkAppUpdateAvailable.mockReset();
    settingsApiMock.installUpdateAndRestart.mockReset();
    settingsApiMock.openAppConfigFolder
      .mockReset()
      .mockResolvedValue(undefined);
    settingsApiMock.openExternal.mockReset().mockResolvedValue(undefined);
  });

  it("shows the checking state, then offers the available update", async () => {
    let resolve!: (v: string | null) => void;
    systemApiMock.checkAppUpdateAvailable.mockReturnValue(
      new Promise((r) => (resolve = r)),
    );
    render(<DatabaseUpgrade payload={payload} />);

    expect(screen.getByText("dbUpgrade.checking")).toBeInTheDocument();
    expect(screen.getByText(payload.error)).toBeInTheDocument();
    expect(screen.getByText(/cc-switch\.db/)).toBeInTheDocument();
    expect(screen.getByText("dbUpgrade.versionInfo")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "dbUpgrade.upgradeNow" }),
    ).not.toBeInTheDocument();

    await act(async () => resolve("3.30.0"));

    expect(screen.getByText("dbUpgrade.updateAvailable")).toBeInTheDocument();
    expect(button("dbUpgrade.upgradeNow")).toBeEnabled();
    // Releases link is only for the incompatible / error phases.
    expect(
      screen.queryByRole("button", { name: "dbUpgrade.openReleases" }),
    ).not.toBeInTheDocument();
  });

  it("explains that upgrading cannot help when no update exists", async () => {
    systemApiMock.checkAppUpdateAvailable.mockResolvedValue(null);
    render(<DatabaseUpgrade payload={payload} />);

    expect(
      await screen.findByText("dbUpgrade.incompatibleTitle"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "dbUpgrade.upgradeNow" }),
    ).not.toBeInTheDocument();

    fireEvent.click(button("dbUpgrade.openReleases"));
    expect(settingsApiMock.openExternal).toHaveBeenCalledWith(
      "https://github.com/farion1231/cc-switch/releases",
    );
  });

  it("still allows an upgrade attempt when the update check fails (offline)", async () => {
    systemApiMock.checkAppUpdateAvailable.mockRejectedValue(
      new Error("offline"),
    );
    render(<DatabaseUpgrade payload={{}} />);

    expect(
      await screen.findByRole("button", { name: "dbUpgrade.upgradeNow" }),
    ).toBeEnabled();
    // No version line without both versions; no "update available" without a version.
    expect(screen.queryByText("dbUpgrade.versionInfo")).not.toBeInTheDocument();
    expect(
      screen.queryByText("dbUpgrade.updateAvailable"),
    ).not.toBeInTheDocument();
  });

  it("streams download progress and locks the other actions while updating", async () => {
    systemApiMock.checkAppUpdateAvailable.mockResolvedValue("3.30.0");
    // A successful install restarts the app and never resolves.
    settingsApiMock.installUpdateAndRestart.mockReturnValue(
      new Promise(() => {}),
    );
    render(<DatabaseUpgrade payload={payload} />);

    fireEvent.click(
      await screen.findByRole("button", { name: "dbUpgrade.upgradeNow" }),
    );

    expect(await screen.findByText("dbUpgrade.preparing")).toBeInTheDocument();
    expect(button("dbUpgrade.openConfigDir")).toBeDisabled();
    expect(button("dbUpgrade.quit")).toBeDisabled();
    await waitFor(() =>
      expect(settingsApiMock.installUpdateAndRestart).toHaveBeenCalledTimes(1),
    );

    act(() =>
      emitTauriEvent("update-download-progress", {
        downloaded: 5 * 1024 * 1024,
        total: 20 * 1024 * 1024,
      }),
    );
    expect(screen.getByText("dbUpgrade.downloading")).toBeInTheDocument();
    expect(screen.getByText("25%")).toBeInTheDocument();
    expect(screen.getByText("5.0 MB / 20.0 MB")).toBeInTheDocument();

    // Unknown total: indeterminate bar, bytes only.
    act(() =>
      emitTauriEvent("update-download-progress", {
        downloaded: 1024 * 1024,
        total: null,
      }),
    );
    expect(screen.getByText("dbUpgrade.preparing")).toBeInTheDocument();
    expect(screen.getByText("1.0 MB")).toBeInTheDocument();
  });

  it("falls back to incompatible when the update vanished before install", async () => {
    systemApiMock.checkAppUpdateAvailable.mockResolvedValue("3.30.0");
    settingsApiMock.installUpdateAndRestart.mockResolvedValue(false);
    render(<DatabaseUpgrade payload={payload} />);

    fireEvent.click(
      await screen.findByRole("button", { name: "dbUpgrade.upgradeNow" }),
    );
    expect(
      await screen.findByText("dbUpgrade.incompatibleTitle"),
    ).toBeInTheDocument();
  });

  it("shows the install error and lets the user retry", async () => {
    systemApiMock.checkAppUpdateAvailable.mockResolvedValue("3.30.0");
    settingsApiMock.installUpdateAndRestart
      .mockRejectedValueOnce(new Error("signature mismatch"))
      .mockRejectedValueOnce("network down");
    render(<DatabaseUpgrade payload={payload} />);

    fireEvent.click(
      await screen.findByRole("button", { name: "dbUpgrade.upgradeNow" }),
    );
    expect(await screen.findByText("signature mismatch")).toBeInTheDocument();
    expect(button("dbUpgrade.openReleases")).toBeInTheDocument();

    fireEvent.click(button("dbUpgrade.retry"));
    expect(await screen.findByText("network down")).toBeInTheDocument();
    expect(settingsApiMock.installUpdateAndRestart).toHaveBeenCalledTimes(2);
  });

  it("opens the config folder, reports failures, and quits on request", async () => {
    systemApiMock.checkAppUpdateAvailable.mockResolvedValue(null);
    const failure = new Error("no file manager");
    settingsApiMock.openAppConfigFolder.mockRejectedValue(failure);
    settingsApiMock.openExternal.mockRejectedValue(failure);
    render(<DatabaseUpgrade payload={payload} />);
    await screen.findByText("dbUpgrade.incompatibleTitle");

    fireEvent.click(button("dbUpgrade.openConfigDir"));
    fireEvent.click(button("dbUpgrade.openReleases"));
    await waitFor(() => {
      expect(reportErrorMock).toHaveBeenCalledWith(
        failure,
        "dbUpgrade.openConfigDir",
      );
      expect(reportErrorMock).toHaveBeenCalledWith(
        failure,
        "dbUpgrade.openReleases",
      );
    });

    fireEvent.click(button("dbUpgrade.quit"));
    expect(exitMock).toHaveBeenCalledWith(0);
  });
});
