/** useToolLifecycle: install / update runs and conflict diagnosis (CCS-1406). */
import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  probe: vi.fn(),
  run: vi.fn(),
}));
vi.mock("@/lib/api", () => ({
  settingsApi: {
    probeToolInstallations: (tools: string[]) => api.probe(tools),
    runToolLifecycleAction: (...args: unknown[]) => api.run(...args),
  },
}));
const toast = vi.hoisted(() => ({
  info: vi.fn(),
  error: vi.fn(),
  success: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast }));

import { useToolLifecycle } from "@/components/settings/about/useToolLifecycle";
import type { ToolVersion } from "@/components/settings/about/toolMeta";

const install = (path: string) =>
  ({ path, version: "1.0.0" }) as unknown as { path: string };

function setup(refreshVersion: string | null = "2.0.0") {
  const refreshTool = vi.fn(
    async (name: string) =>
      ({
        name,
        version: refreshVersion,
        latest_version: "2.0.0",
      }) as unknown as ToolVersion,
  );
  const view = renderHook(() =>
    useToolLifecycle({
      toolVersionByName: new Map([
        [
          "claude",
          {
            name: "claude",
            version: "1.0.0",
            latest_version: "2.0.0",
          } as unknown as ToolVersion,
        ],
      ]),
      wslShellByTool: {},
      refreshTool,
    }),
  );
  return { ...view, refreshTool };
}

describe("useToolLifecycle", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    Object.values(toast).forEach((fn) => fn.mockReset());
    api.run.mockResolvedValue(undefined);
  });

  it("reports no conflict after diagnosing every tool", async () => {
    api.probe.mockResolvedValue([]);
    const { result } = setup();
    await act(() => result.current.handleDiagnoseAll());
    expect(toast.info).toHaveBeenCalledWith(
      "settings.toolDiagnoseNoConflict",
      expect.anything(),
    );
    expect(result.current.toolDiagnostics).toEqual({});
  });

  it("records the installs of a conflicting tool", async () => {
    api.probe.mockResolvedValue([
      {
        tool: "codex",
        is_conflict: true,
        installs: [install("/a"), install("/b")],
      },
    ]);
    const { result } = setup();
    await act(() => result.current.handleDiagnoseAll());
    expect(result.current.toolDiagnostics.codex).toHaveLength(2);
  });

  it("installs a tool and refreshes its version", async () => {
    const { result, refreshTool } = setup();
    await act(() => result.current.handleRunToolAction(["claude"], "install"));
    expect(api.run).toHaveBeenCalledWith(["claude"], "install", {});
    expect(refreshTool).toHaveBeenCalledWith("claude", {});
    expect(result.current.isAnyBusy).toBe(false);
  });

  it("asks before updating a tool installed in several places", async () => {
    api.probe.mockResolvedValue([
      { tool: "claude", needs_confirmation: true, installs: [] },
    ]);
    const { result } = setup();
    await act(() => result.current.handleRunToolAction(["claude"], "update"));
    expect(api.run).not.toHaveBeenCalled();
    expect(result.current.pendingUpgrade?.toolNames).toEqual(["claude"]);

    act(() => result.current.handleConfirmUpgrade());
    await waitFor(() =>
      expect(api.run).toHaveBeenCalledWith(["claude"], "update", {}),
    );
    expect(result.current.pendingUpgrade).toBeNull();
  });

  it("treats an update that left the version unchanged as a soft failure", async () => {
    api.probe.mockResolvedValue([]);
    const { result } = setup("1.0.0");
    await act(() => result.current.handleRunToolAction(["claude"], "update"));
    expect(api.run).toHaveBeenCalled();
    expect(toast.success).not.toHaveBeenCalled();
  });
});
