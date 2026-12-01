import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { DoctorReport } from "@/lib/api/doctor";

const doctorMocks = vi.hoisted(() => ({
  run: vi.fn(),
  setTrayHealth: vi.fn(),
}));
const getToolVersions = vi.hoisted(() => vi.fn());
const toastMocks = vi.hoisted(() => ({
  warning: vi.fn(),
  info: vi.fn(),
}));

vi.mock("sonner", () => ({ toast: toastMocks }));
vi.mock("@/lib/api/doctor", () => ({ doctorApi: doctorMocks }));
vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    settingsApi: { ...actual.settingsApi, getToolVersions },
  };
});

import {
  STARTUP_CHECK_DELAY_MS,
  TOOL_CHECK_DELAY_MS,
  useHealthMonitor,
} from "@/hooks/useHealthMonitor";
import { TOOL_UPDATE_CHECKED_KEY } from "@/lib/health";
import { queryKeys } from "@/lib/query/keys";

const report: DoctorReport = {
  generatedAt: "2026-12-01T10:00:00Z",
  overall: "error",
  checks: [
    {
      id: "startup.logDir",
      category: "startup",
      severity: "error",
      code: "logDirNotWritable",
      app: null,
      target: null,
      detail: null,
      fixes: ["openFolder"],
    },
  ],
  locations: [],
  envConflicts: [],
};

const version = (name: string, v: string, latest: string) => ({
  name,
  version: v,
  latest_version: latest,
  error: null,
  installed_but_broken: false,
  env_type: "native",
  wsl_distro: null,
});

describe("useHealthMonitor (PLAT-F3 / PLAT-F5 / PLAT-F6)", () => {
  let client: QueryClient;
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );

  beforeEach(() => {
    vi.useFakeTimers();
    client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    localStorage.removeItem(TOOL_UPDATE_CHECKED_KEY);
    doctorMocks.run.mockResolvedValue(report);
    doctorMocks.setTrayHealth.mockResolvedValue(undefined);
    getToolVersions.mockResolvedValue([
      version("claude", "1.0.0", "1.2.0"),
      version("codex", "2.0.0", "2.0.0"),
    ]);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("runs the startup self-check once after a delay and offers to open Doctor", async () => {
    const onOpenDoctor = vi.fn();
    renderHook(() => useHealthMonitor({ onOpenDoctor, onOpenAbout: vi.fn() }), {
      wrapper,
    });
    expect(doctorMocks.run).not.toHaveBeenCalled();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(STARTUP_CHECK_DELAY_MS);
    });
    expect(doctorMocks.run).toHaveBeenCalledTimes(1);
    expect(toastMocks.warning).toHaveBeenCalledTimes(1);
    const options = toastMocks.warning.mock.calls[0][1] as {
      action: { onClick: () => void };
    };
    options.action.onClick();
    expect(onOpenDoctor).toHaveBeenCalled();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(50);
    });
    // The tray mirrors the red state.
    expect(doctorMocks.setTrayHealth).toHaveBeenLastCalledWith(
      "error",
      "doctor.tray.problems",
    );
  });

  it("checks tool updates when due, shares the cache and records the time", async () => {
    const onOpenAbout = vi.fn();
    doctorMocks.run.mockResolvedValue({ ...report, checks: [], overall: "ok" });
    renderHook(() => useHealthMonitor({ onOpenDoctor: vi.fn(), onOpenAbout }), {
      wrapper,
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TOOL_CHECK_DELAY_MS);
    });
    expect(getToolVersions).toHaveBeenCalledTimes(1);
    expect(client.getQueryData(queryKeys.toolVersion("claude"))).toMatchObject({
      latest_version: "1.2.0",
    });
    expect(
      Number(localStorage.getItem(TOOL_UPDATE_CHECKED_KEY)),
    ).toBeGreaterThan(0);
    expect(toastMocks.info).toHaveBeenCalledTimes(1);
    expect(toastMocks.info.mock.calls[0][1]).toMatchObject({
      description: "claude",
    });
    expect(doctorMocks.setTrayHealth).toHaveBeenLastCalledWith(
      "info",
      "doctor.tray.toolUpdates",
    );
  });

  it("skips the tool check when the last one was recent", async () => {
    localStorage.setItem(TOOL_UPDATE_CHECKED_KEY, String(Date.now()));
    renderHook(
      () => useHealthMonitor({ onOpenDoctor: vi.fn(), onOpenAbout: vi.fn() }),
      { wrapper },
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TOOL_CHECK_DELAY_MS);
    });
    expect(getToolVersions).not.toHaveBeenCalled();
  });
});
