import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DatabaseUpgrade } from "@/components/DatabaseUpgrade";
import { server } from "../msw/server";

const exitMock = vi.fn<(code?: number) => Promise<void>>();
const closeMock = vi.fn<() => Promise<void>>();
const exitAppCommand = vi.fn<(body: unknown) => Response>();

vi.mock("@tauri-apps/plugin-process", () => ({
  exit: (code?: number) => exitMock(code),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ close: () => closeMock() }),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("DatabaseUpgrade", () => {
  beforeEach(() => {
    exitMock.mockReset();
    closeMock.mockReset();
    closeMock.mockResolvedValue(undefined);
    exitAppCommand.mockReset();
    exitAppCommand.mockImplementation(() => HttpResponse.json(null));
    server.use(
      http.post("http://tauri.local/exit_app", async ({ request }) =>
        exitAppCommand(await request.json()),
      ),
      http.post("http://tauri.local/check_app_update_available", () =>
        HttpResponse.json(null),
      ),
    );
  });

  const renderScreen = () =>
    render(
      <DatabaseUpgrade
        payload={{
          kind: "db_version_too_new",
          path: "/home/u/.cc-switch/cc-switch.db",
          db_version: 9,
          supported_version: 8,
        }}
      />,
    );

  it("Quit calls plugin-process exit(0)", async () => {
    exitMock.mockResolvedValue(undefined);
    renderScreen();

    const quit = screen.getByRole("button", { name: "dbUpgrade.quit" });
    fireEvent.click(quit);

    await waitFor(() => expect(exitMock).toHaveBeenCalledWith(0));
    expect(exitAppCommand).not.toHaveBeenCalled();
    expect(closeMock).not.toHaveBeenCalled();
  });

  it("Quit falls back to the exit_app command when exit is rejected", async () => {
    exitMock.mockRejectedValue(new Error("process.exit not allowed"));
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    renderScreen();

    fireEvent.click(screen.getByRole("button", { name: "dbUpgrade.quit" }));

    await waitFor(() =>
      expect(exitAppCommand).toHaveBeenCalledWith({ code: 0 }),
    );
    expect(exitMock).toHaveBeenCalledWith(0);
    expect(closeMock).not.toHaveBeenCalled();
    errorSpy.mockRestore();
  });

  it("Quit closes the window only when exit and exit_app both fail", async () => {
    exitMock.mockRejectedValue(new Error("process.exit not allowed"));
    exitAppCommand.mockImplementation(
      () => new Response("exit_app unavailable", { status: 500 }),
    );
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    renderScreen();

    fireEvent.click(screen.getByRole("button", { name: "dbUpgrade.quit" }));

    await waitFor(() => expect(closeMock).toHaveBeenCalledTimes(1));
    expect(exitMock).toHaveBeenCalledWith(0);
    expect(exitAppCommand).toHaveBeenCalledTimes(1);
    errorSpy.mockRestore();
  });
});
