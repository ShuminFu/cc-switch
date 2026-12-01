import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { DoctorCheck, DoctorReport } from "@/lib/api/doctor";

const doctorMocks = vi.hoisted(() => ({
  run: vi.fn(),
  applyFix: vi.fn(),
  readLog: vi.fn(),
  exportBundle: vi.fn(),
}));
const startProxyServer = vi.hoisted(() => vi.fn());
const deleteEnvVars = vi.hoisted(() => vi.fn());
const providerMocks = vi.hoisted(() => ({
  getCurrent: vi.fn(),
  switch: vi.fn(),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn(), info: vi.fn() },
}));
vi.mock("@/lib/api/doctor", () => ({ doctorApi: doctorMocks }));
vi.mock("@/lib/api/env", () => ({ deleteEnvVars }));
vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    proxyApi: { startProxyServer },
    providersApi: providerMocks,
    settingsApi: {
      ...actual.settingsApi,
      saveFileDialog: vi.fn().mockResolvedValue(null),
      getLogConfig: vi.fn().mockRejectedValue(new Error("no tauri")),
    },
  };
});
// The log viewer has its own test; keep this one focused on checks.
vi.mock("@/components/doctor/LogViewer", () => ({ LogViewer: () => null }));

import { DoctorPanel } from "@/components/doctor/DoctorPanel";

const check = (
  partial: Partial<DoctorCheck> & Pick<DoctorCheck, "id" | "code">,
): DoctorCheck => ({
  category: "config",
  severity: "warning",
  app: "codex",
  target: null,
  detail: null,
  fixes: [],
  ...partial,
});

const report = (checks: DoctorCheck[]): DoctorReport => ({
  generatedAt: "2026-12-01T10:00:00+00:00",
  overall: checks.some((c) => c.severity === "error")
    ? "error"
    : checks.some((c) => c.severity === "warning")
      ? "warning"
      : "ok",
  checks,
  locations: [
    {
      app: "codex",
      dir: "~/.codex",
      source: "env",
      envVar: "CODEX_HOME",
      dirExists: true,
      dirSymlinkTarget: null,
      files: [
        {
          path: "~/.codex/auth.json",
          exists: true,
          symlinkTarget: null,
          brokenSymlink: false,
          mode: 0o644,
          tooPermissive: true,
          hasBom: false,
          hasCrlf: false,
          parses: true,
          parseError: null,
        },
      ],
    },
  ],
  envConflicts: [
    {
      app: "claude",
      conflicts: [
        {
          varName: "ANTHROPIC_API_KEY",
          varValue: "sk-a…xyz1",
          sourceType: "file",
          sourcePath: "~/.zshrc",
        },
      ],
    },
  ],
});

const renderPanel = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return render(<DoctorPanel />, { wrapper });
};

describe("DoctorPanel (UX-F6 / LIVE-F4)", () => {
  beforeEach(() => {
    doctorMocks.applyFix.mockResolvedValue(null);
    startProxyServer.mockResolvedValue({ address: "127.0.0.1", port: 1 });
    deleteEnvVars.mockResolvedValue({
      backupPath: "/b.json",
      timestamp: "t",
      conflicts: [],
    });
  });

  it("shows a healthy state when there are no problems", async () => {
    doctorMocks.run.mockResolvedValue(report([]));
    renderPanel();
    expect(await screen.findByText("doctor.noProblems")).toBeInTheDocument();
    expect(screen.getByText("doctor.overall.ok")).toBeInTheDocument();
    // Config locations are listed with their source.
    expect(screen.getByText("doctor.locations.source.env")).toBeInTheDocument();
  });

  it("runs a direct backend fix without confirmation", async () => {
    doctorMocks.run.mockResolvedValue(
      report([
        check({
          id: "mode",
          code: "filePermissive",
          target: "/home/u/.codex/auth.json",
          fixes: ["chmod600"],
        }),
      ]),
    );
    renderPanel();
    fireEvent.click(await screen.findByText("doctor.fixes.chmod600"));
    await waitFor(() =>
      expect(doctorMocks.applyFix).toHaveBeenCalledWith(
        "chmod600",
        "/home/u/.codex/auth.json",
      ),
    );
    // The report is refreshed after a fix.
    await waitFor(() => expect(doctorMocks.run).toHaveBeenCalledTimes(2));
  });

  it("asks before rewriting a file", async () => {
    doctorMocks.run.mockResolvedValue(
      report([
        check({
          id: "bom",
          code: "fileBom",
          target: "/x/settings.json",
          fixes: ["normalizeText"],
        }),
      ]),
    );
    renderPanel();
    fireEvent.click(await screen.findByText("doctor.fixes.normalizeText"));
    expect(doctorMocks.applyFix).not.toHaveBeenCalled();
    expect(
      await screen.findByText("doctor.confirm.normalizeText"),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    await waitFor(() =>
      expect(doctorMocks.applyFix).toHaveBeenCalledWith(
        "normalizeText",
        "/x/settings.json",
      ),
    );
  });

  it("handles UI-side fixes with existing commands", async () => {
    doctorMocks.run.mockResolvedValue(
      report([
        check({
          id: "takeover",
          code: "takeoverBroken",
          severity: "error",
          app: "claude",
          fixes: ["startProxy"],
        }),
        check({
          id: "env",
          code: "envConflict",
          app: "claude",
          fixes: ["removeEnvVars"],
        }),
      ]),
    );
    renderPanel();
    expect(await screen.findByText("doctor.overall.error")).toBeInTheDocument();
    fireEvent.click(screen.getByText("doctor.fixes.startProxy"));
    await waitFor(() => expect(startProxyServer).toHaveBeenCalledTimes(1));
    expect(doctorMocks.applyFix).not.toHaveBeenCalled();

    await waitFor(() =>
      expect(screen.getByText("doctor.fixes.removeEnvVars")).toBeEnabled(),
    );
    fireEvent.click(screen.getByText("doctor.fixes.removeEnvVars"));
    expect(
      await screen.findByText("doctor.confirm.removeEnvVars"),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    await waitFor(() =>
      expect(deleteEnvVars).toHaveBeenCalledWith([
        expect.objectContaining({ varName: "ANTHROPIC_API_KEY" }),
      ]),
    );
  });

  it("orders errors before warnings", async () => {
    doctorMocks.run.mockResolvedValue(
      report([
        check({ id: "w", code: "fileBom" }),
        check({ id: "e", code: "fileParseError", severity: "error" }),
      ]),
    );
    renderPanel();
    await screen.findByText("doctor.codes.fileBom");
    const ids = screen
      .getAllByTestId(/^doctor-check-/)
      .map((el) => el.getAttribute("data-testid"));
    expect(ids).toEqual(["doctor-check-e", "doctor-check-w"]);
  });
});
