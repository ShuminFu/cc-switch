import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const settingsApi = vi.hoisted(() => ({
  checkAppUpdateAvailable: vi.fn(),
  installUpdateAndRestart: vi.fn(),
  openExternal: vi.fn(),
  openAppConfigFolder: vi.fn(),
}));
const exitMock = vi.hoisted(() => vi.fn());
type Handler = (event: { payload: unknown }) => void;
const progress = vi.hoisted(() => ({
  handler: null as Handler | null,
  unlisten: vi.fn(),
}));

vi.mock("@/lib/api/settings", () => ({ settingsApi }));
vi.mock("@tauri-apps/plugin-process", () => ({ exit: exitMock }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_name: string, handler: Handler) => {
    progress.handler = handler;
    return progress.unlisten;
  }),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, fallbackOrOptions?: unknown) =>
      typeof fallbackOrOptions === "string"
        ? `${key}|${fallbackOrOptions}`
        : key,
  }),
}));

import { DatabaseUpgrade } from "@/components/DatabaseUpgrade";

const payload = {
  path: "/home/u/.cc-switch/cc-switch.db",
  db_version: 18,
  supported_version: 17,
};

describe("DatabaseUpgrade (INFRA-12)", () => {
  beforeEach(() => {
    Object.values(settingsApi).forEach((fn) => fn.mockReset());
    exitMock.mockReset();
    progress.handler = null;
    progress.unlisten.mockReset();
  });

  it("offers an in-app upgrade when an update exists and shows download progress", async () => {
    settingsApi.checkAppUpdateAvailable.mockResolvedValue("3.18.0");
    let finish: (v: boolean) => void = () => {};
    settingsApi.installUpdateAndRestart.mockReturnValue(
      new Promise<boolean>((resolve) => (finish = resolve)),
    );
    render(<DatabaseUpgrade payload={payload} />);

    expect(screen.getByText(/dbUpgrade\.checking/)).toBeInTheDocument();
    const upgrade = await screen.findByRole("button", {
      name: /dbUpgrade\.upgradeNow/,
    });
    expect(
      screen.getByText(payload.path, { exact: false }),
    ).toBeInTheDocument();

    fireEvent.click(upgrade);
    await waitFor(() => expect(progress.handler).not.toBeNull());
    act(() =>
      progress.handler!({
        payload: { downloaded: 512 * 1024, total: 1024 * 1024 },
      }),
    );
    expect(await screen.findByText(/50%/)).toBeInTheDocument();
    // Leaving the app is disabled while the update runs
    expect(
      screen.getByRole("button", { name: /dbUpgrade\.quit/ }),
    ).toBeDisabled();

    await act(async () => finish(true));
    expect(settingsApi.installUpdateAndRestart).toHaveBeenCalledTimes(1);
  });

  it("explains that upgrading cannot help when already on the latest version", async () => {
    settingsApi.checkAppUpdateAvailable.mockResolvedValue(null);
    render(<DatabaseUpgrade payload={payload} />);

    expect(
      await screen.findByText(/dbUpgrade\.incompatibleTitle/),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /dbUpgrade\.upgradeNow/ }),
    ).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: /dbUpgrade\.openReleases/ }),
    );
    expect(settingsApi.openExternal).toHaveBeenCalledWith(
      "https://github.com/farion1231/cc-switch/releases",
    );
    fireEvent.click(screen.getByRole("button", { name: /dbUpgrade\.quit/ }));
    expect(exitMock).toHaveBeenCalledWith(0);
  });

  it("still allows an upgrade when the update check fails, and shows a retry on error", async () => {
    settingsApi.checkAppUpdateAvailable.mockRejectedValue(new Error("offline"));
    settingsApi.installUpdateAndRestart.mockRejectedValue(
      new Error("signature mismatch"),
    );
    render(<DatabaseUpgrade payload={payload} />);

    fireEvent.click(
      await screen.findByRole("button", { name: /dbUpgrade\.upgradeNow/ }),
    );
    expect(await screen.findByText(/signature mismatch/)).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /dbUpgrade\.retry/ }),
    ).toBeInTheDocument();
    expect(progress.unlisten).toHaveBeenCalled();
  });

  it("falls back to the incompatible state if the update vanished before install", async () => {
    settingsApi.checkAppUpdateAvailable.mockResolvedValue("3.18.0");
    settingsApi.installUpdateAndRestart.mockResolvedValue(false);
    render(<DatabaseUpgrade payload={payload} />);

    fireEvent.click(
      await screen.findByRole("button", { name: /dbUpgrade\.upgradeNow/ }),
    );
    expect(
      await screen.findByText(/dbUpgrade\.incompatibleTitle/),
    ).toBeInTheDocument();
  });
});
