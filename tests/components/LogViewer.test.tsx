import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { LogTail } from "@/lib/api/doctor";

const readLog = vi.hoisted(() => vi.fn());
const copyText = vi.hoisted(() => vi.fn());
const settingsMocks = vi.hoisted(() => ({
  getLogConfig: vi.fn(),
  setLogConfig: vi.fn(),
  openAppConfigFolder: vi.fn(),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("@/lib/api/doctor", () => ({ doctorApi: { readLog } }));
vi.mock("@/lib/api/settings", () => ({ settingsApi: settingsMocks }));
vi.mock("@/lib/clipboard", () => ({ copyText }));

import { LogViewer } from "@/components/doctor/LogViewer";

const tail = (n: number): LogTail => ({
  file: "~/.cc-switch/logs/cc-switch.log",
  exists: true,
  matched: n,
  truncated: false,
  lines: Array.from({ length: n }, (_, i) => ({
    timestamp: "2026-12-01 10:00:00",
    level: i % 2 ? "WARN" : "INFO",
    target: "cc_switch",
    message: `line ${i}`,
  })),
});

describe("LogViewer (PLAT-F2)", () => {
  beforeEach(() => {
    readLog.mockResolvedValue(tail(3));
    copyText.mockResolvedValue(undefined);
    settingsMocks.getLogConfig.mockResolvedValue({
      enabled: true,
      level: "info",
    });
    settingsMocks.setLogConfig.mockResolvedValue(true);
  });

  it("loads the tail and re-queries when the level filter changes", async () => {
    render(<LogViewer />);
    expect(
      await screen.findByText("2026-12-01 10:00:00 [INFO] [cc_switch] line 0"),
    ).toBeInTheDocument();
    expect(readLog).toHaveBeenLastCalledWith(
      expect.objectContaining({ minLevel: "info", source: "current" }),
    );

    fireEvent.change(screen.getByLabelText("doctor.logs.filterLevel"), {
      target: { value: "error" },
    });
    await waitFor(() =>
      expect(readLog).toHaveBeenLastCalledWith(
        expect.objectContaining({ minLevel: "error" }),
      ),
    );
  });

  it("passes the search text and the previous-run source", async () => {
    render(<LogViewer />);
    await screen.findByText(/line 0/);
    fireEvent.change(screen.getByLabelText("doctor.logs.search"), {
      target: { value: " proxy " },
    });
    fireEvent.click(screen.getByLabelText("doctor.logs.previousRun"));
    await waitFor(() =>
      expect(readLog).toHaveBeenLastCalledWith(
        expect.objectContaining({ search: "proxy", source: "previous" }),
      ),
    );
  });

  it("copies at most the last 200 lines", async () => {
    readLog.mockResolvedValue(tail(250));
    render(<LogViewer />);
    await screen.findByText(/line 249/);
    fireEvent.click(screen.getByText("doctor.logs.copy"));
    await waitFor(() => expect(copyText).toHaveBeenCalledTimes(1));
    const copied = (copyText.mock.calls[0][0] as string).split("\n");
    expect(copied).toHaveLength(200);
    expect(copied[0]).toContain("line 50");
    expect(copied[199]).toContain("line 249");
  });

  it("changes the runtime log level", async () => {
    render(<LogViewer />);
    const select = await screen.findByLabelText("doctor.logs.runtimeLevel");
    fireEvent.change(select, { target: { value: "debug" } });
    await waitFor(() =>
      expect(settingsMocks.setLogConfig).toHaveBeenCalledWith({
        enabled: true,
        level: "debug",
      }),
    );
  });

  it("says when there is no log file", async () => {
    readLog.mockResolvedValue({ ...tail(0), exists: false });
    render(<LogViewer />);
    expect(await screen.findByText("doctor.logs.noFile")).toBeInTheDocument();
  });
});
