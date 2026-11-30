import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useAppVersion } from "@/components/settings/about/useAppVersion";
import {
  resetToolVersionsCache,
  useToolVersions,
} from "@/components/settings/about/useToolVersions";
import { useToolLifecycle } from "@/components/settings/about/useToolLifecycle";
import type { ToolVersion } from "@/components/settings/about/toolConfig";
import { createTestQueryClient } from "../utils/testQueryClient";

const api = vi.hoisted(() => ({
  getToolVersions: vi.fn(),
  runToolLifecycleAction: vi.fn(),
  probeToolInstallations: vi.fn(),
}));
const getVersionMock = vi.hoisted(() => vi.fn());
const toastMock = vi.hoisted(() => ({
  error: vi.fn(),
  success: vi.fn(),
  warning: vi.fn(),
  info: vi.fn(),
}));

vi.mock("@/lib/api", () => ({ settingsApi: api }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: getVersionMock }));
vi.mock("sonner", () => ({ toast: toastMock }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {children}
  </QueryClientProvider>
);

const tool = (name: string, overrides: Partial<ToolVersion> = {}) => ({
  name,
  version: "1.0.0",
  latest_version: "1.0.0",
  error: null,
  installed_but_broken: false,
  env_type: "linux" as const,
  wsl_distro: null,
  ...overrides,
});

describe("useAppVersion", () => {
  it("returns the app version once loaded", async () => {
    getVersionMock.mockResolvedValue("3.17.0");
    const { result } = renderHook(() => useAppVersion(), { wrapper });
    expect(result.current.isLoadingVersion).toBe(true);
    await waitFor(() => expect(result.current.isLoadingVersion).toBe(false));
    expect(result.current.version).toBe("3.17.0");
  });

  it("falls back to null when the version cannot be read", async () => {
    getVersionMock.mockRejectedValue(new Error("boom"));
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const { result } = renderHook(() => useAppVersion(), { wrapper });
    await waitFor(() => expect(result.current.isLoadingVersion).toBe(false));
    expect(result.current.version).toBeNull();
    error.mockRestore();
  });
});

describe("useToolVersions", () => {
  beforeEach(() => {
    resetToolVersionsCache();
    Object.values(api).forEach((fn) => fn.mockReset());
  });

  it("probes every tool on mount and lists outdated ones", async () => {
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) =>
        name === "codex" ? tool(name, { latest_version: "2.0.0" }) : tool(name),
      ),
    );
    const { result } = renderHook(() => useToolVersions());
    await waitFor(() => expect(result.current.isLoadingTools).toBe(false));
    expect(api.getToolVersions).toHaveBeenCalledTimes(7);
    expect(result.current.toolVersionByName.get("claude")?.version).toBe(
      "1.0.0",
    );
    expect(result.current.updatableToolNames).toEqual(["codex"]);
  });

  it("reuses the fresh module cache on remount", async () => {
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => tool(name)),
    );
    const first = renderHook(() => useToolVersions());
    await waitFor(() =>
      expect(first.result.current.isLoadingTools).toBe(false),
    );
    first.unmount();

    api.getToolVersions.mockClear();
    const second = renderHook(() => useToolVersions());
    expect(second.result.current.isLoadingTools).toBe(false);
    expect(second.result.current.toolVersionByName.size).toBe(7);
    expect(api.getToolVersions).not.toHaveBeenCalled();
  });

  it("re-probes a single tool when its WSL shell changes", async () => {
    api.getToolVersions.mockImplementation(async (names: string[]) =>
      names.map((name) => tool(name)),
    );
    const { result } = renderHook(() => useToolVersions());
    await waitFor(() => expect(result.current.isLoadingTools).toBe(false));
    api.getToolVersions.mockClear();

    await act(async () => {
      await result.current.handleToolShellChange("claude", "zsh");
    });
    expect(api.getToolVersions).toHaveBeenCalledWith(["claude"], {
      claude: { wslShell: "zsh" },
    });
    expect(result.current.wslShellByTool.claude).toEqual({ wslShell: "zsh" });
  });
});

describe("useToolLifecycle", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
  });

  it("installs a tool and reports success", async () => {
    api.runToolLifecycleAction.mockResolvedValue(undefined);
    const refreshToolVersions = vi.fn(async () => [tool("claude")]);
    const { result } = renderHook(() =>
      useToolLifecycle({
        toolVersionByName: new Map(),
        wslShellByTool: {},
        refreshToolVersions,
      }),
    );
    await act(async () => {
      await result.current.handleRunToolAction(["claude"], "install");
    });
    expect(api.runToolLifecycleAction).toHaveBeenCalledWith(
      ["claude"],
      "install",
      {},
    );
    expect(api.probeToolInstallations).not.toHaveBeenCalled();
    expect(refreshToolVersions).toHaveBeenCalledWith(["claude"], {});
    expect(toastMock.success).toHaveBeenCalled();
    expect(result.current.isAnyBusy).toBe(false);
  });

  it("asks for confirmation before updating a multi-install tool", async () => {
    const plan = {
      tool: "codex",
      installs: [],
      is_conflict: true,
      needs_confirmation: true,
      command: "npm i -g @openai/codex@latest",
      anchored: true,
    };
    api.probeToolInstallations.mockResolvedValue([plan]);
    api.runToolLifecycleAction.mockResolvedValue(undefined);
    const refreshToolVersions = vi.fn(async () => [
      tool("codex", { version: "2.0.0", latest_version: "2.0.0" }),
    ]);
    const { result } = renderHook(() =>
      useToolLifecycle({
        toolVersionByName: new Map([
          ["codex", tool("codex", { latest_version: "2.0.0" })],
        ]),
        wslShellByTool: {},
        refreshToolVersions,
      }),
    );

    await act(async () => {
      await result.current.handleRunToolAction(["codex"], "update");
    });
    expect(result.current.pendingUpgrade?.plans).toEqual([plan]);
    expect(api.runToolLifecycleAction).not.toHaveBeenCalled();

    await act(async () => {
      result.current.handleConfirmUpgrade();
    });
    await waitFor(() =>
      expect(api.runToolLifecycleAction).toHaveBeenCalledWith(
        ["codex"],
        "update",
        {},
      ),
    );
    expect(result.current.pendingUpgrade).toBeNull();
  });

  it("records conflicts found by the diagnose-all button", async () => {
    const installs = [
      { path: "/a/codex", version: "1.0.0" },
      { path: "/b/codex", version: "0.9.0" },
    ];
    api.probeToolInstallations.mockResolvedValue([
      {
        tool: "codex",
        installs,
        is_conflict: true,
        needs_confirmation: true,
        command: "",
        anchored: false,
      },
    ]);
    const { result } = renderHook(() =>
      useToolLifecycle({
        toolVersionByName: new Map(),
        wslShellByTool: {},
        refreshToolVersions: vi.fn(async () => []),
      }),
    );
    await act(async () => {
      await result.current.handleDiagnoseAll();
    });
    expect(result.current.toolDiagnostics.codex).toEqual(installs);
    expect(result.current.isDiagnosingAll).toBe(false);
  });
});
