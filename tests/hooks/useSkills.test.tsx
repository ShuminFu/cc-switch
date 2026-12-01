import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useAddSkillRepo,
  useDeleteSkillBackup,
  useInstallSkill,
  useInstallSkillsFromZip,
  useInstalledSkills,
  useRemoveSkillRepo,
  useRestoreSkillBackup,
  useSearchSkillsSh,
  useToggleSkillApp,
  useUninstallSkill,
  useUpdateSkill,
} from "@/hooks/useSkills";
import type { DiscoverableSkill, InstalledSkill } from "@/lib/api/skills";
import { createQueryWrapper } from "../utils/queryWrapper";

const skillsApi = vi.hoisted(() => ({
  getInstalled: vi.fn(),
  getBackups: vi.fn(),
  deleteBackup: vi.fn(),
  discoverAvailable: vi.fn(),
  installUnified: vi.fn(),
  uninstallUnified: vi.fn(),
  restoreBackup: vi.fn(),
  toggleApp: vi.fn(),
  scanUnmanaged: vi.fn(),
  importFromApps: vi.fn(),
  getRepos: vi.fn(),
  addRepo: vi.fn(),
  removeRepo: vi.fn(),
  installFromZip: vi.fn(),
  checkUpdates: vi.fn(),
  updateSkill: vi.fn(),
  searchSkillsSh: vi.fn(),
}));

vi.mock("@/lib/api/skills", () => ({ skillsApi }));

const INSTALLED = ["skills", "installed"];
const DISCOVERABLE = ["skills", "discoverable"];

function installed(id: string, name = id): InstalledSkill {
  return {
    id,
    name,
    directory: id,
    apps: {
      claude: true,
      codex: false,
      gemini: false,
      opencode: false,
      openclaw: false,
      hermes: false,
    },
    installedAt: 0,
    updatedAt: 0,
  } as InstalledSkill;
}

const discoverable: DiscoverableSkill = {
  key: "pdf:anthropics:skills",
  name: "PDF",
  description: "pdf tools",
  directory: "skills/PDF",
  repoOwner: "Anthropics",
  repoName: "Skills",
  repoBranch: "main",
  readmeUrl: null,
};

describe("useSkills hooks", () => {
  beforeEach(() => {
    Object.values(skillsApi).forEach((fn) => fn.mockReset());
  });

  it("loads installed skills", async () => {
    skillsApi.getInstalled.mockResolvedValue([installed("a")]);
    const { wrapper } = createQueryWrapper();
    const { result } = renderHook(() => useInstalledSkills(), { wrapper });
    await waitFor(() => expect(result.current.data).toHaveLength(1));
  });

  it("adds an installed skill to the cache and marks it installed in discovery", async () => {
    skillsApi.installUnified.mockResolvedValue(installed("pdf"));
    const { wrapper, queryClient } = createQueryWrapper();
    queryClient.setQueryData(INSTALLED, [installed("a")]);
    queryClient.setQueryData(DISCOVERABLE, [
      { ...discoverable, installed: false },
      { ...discoverable, key: "other:x:y", installed: false },
    ]);

    const { result } = renderHook(() => useInstallSkill(), { wrapper });
    await act(() =>
      result.current.mutateAsync({
        skill: discoverable,
        currentApp: "claude",
      }),
    );

    expect(skillsApi.installUnified).toHaveBeenCalledWith(
      discoverable,
      "claude",
    );
    expect(
      queryClient.getQueryData<InstalledSkill[]>(INSTALLED)?.map((s) => s.id),
    ).toEqual(["a", "pdf"]);
    const discovered =
      queryClient.getQueryData<(DiscoverableSkill & { installed: boolean })[]>(
        DISCOVERABLE,
      );
    expect(discovered?.map((s) => s.installed)).toEqual([true, false]);
  });

  it("removes an uninstalled skill from the caches", async () => {
    skillsApi.uninstallUnified.mockResolvedValue({ backupPath: null });
    const { wrapper, queryClient } = createQueryWrapper();
    queryClient.setQueryData(INSTALLED, [installed("a"), installed("pdf")]);
    queryClient.setQueryData(DISCOVERABLE, [
      { ...discoverable, installed: true },
    ]);

    const { result } = renderHook(() => useUninstallSkill(), { wrapper });
    await act(() =>
      result.current.mutateAsync({ id: "pdf", skillKey: discoverable.key }),
    );

    expect(
      queryClient.getQueryData<InstalledSkill[]>(INSTALLED)?.map((s) => s.id),
    ).toEqual(["a"]);
    expect(
      queryClient.getQueryData<{ installed: boolean }[]>(DISCOVERABLE)?.[0]
        .installed,
    ).toBe(false);
  });

  it("replaces an updated skill and drops its pending update", async () => {
    skillsApi.updateSkill.mockResolvedValue(installed("a", "A v2"));
    const { wrapper, queryClient } = createQueryWrapper();
    queryClient.setQueryData(INSTALLED, [installed("a"), installed("b")]);
    queryClient.setQueryData(["skills", "updates"], [{ id: "a" }, { id: "b" }]);

    const { result } = renderHook(() => useUpdateSkill(), { wrapper });
    await act(() => result.current.mutateAsync("a"));

    expect(
      queryClient.getQueryData<InstalledSkill[]>(INSTALLED)?.map((s) => s.name),
    ).toEqual(["A v2", "b"]);
    expect(queryClient.getQueryData(["skills", "updates"])).toEqual([
      { id: "b" },
    ]);
  });

  it("appends skills installed from a zip", async () => {
    skillsApi.installFromZip.mockResolvedValue([installed("z1")]);
    const { wrapper, queryClient } = createQueryWrapper();

    const { result } = renderHook(() => useInstallSkillsFromZip(), {
      wrapper,
    });
    await act(() =>
      result.current.mutateAsync({
        filePath: "/tmp/s.zip",
        currentApp: "codex",
      }),
    );
    expect(skillsApi.installFromZip).toHaveBeenCalledWith(
      "/tmp/s.zip",
      "codex",
    );
    expect(
      queryClient.getQueryData<InstalledSkill[]>(INSTALLED)?.map((s) => s.id),
    ).toEqual(["z1"]);
  });

  it("invalidates the right caches for toggle, restore, backup and repo mutations", async () => {
    skillsApi.toggleApp.mockResolvedValue(true);
    skillsApi.restoreBackup.mockResolvedValue(installed("a"));
    skillsApi.deleteBackup.mockResolvedValue(undefined);
    skillsApi.addRepo.mockResolvedValue(true);
    skillsApi.removeRepo.mockResolvedValue(true);
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const keys = () =>
      invalidate.mock.calls.map(
        (call) => (call[0] as { queryKey: unknown }).queryKey,
      );

    const toggle = renderHook(() => useToggleSkillApp(), { wrapper });
    await act(() =>
      toggle.result.current.mutateAsync({
        id: "a",
        app: "gemini",
        enabled: true,
      }),
    );
    expect(skillsApi.toggleApp).toHaveBeenCalledWith("a", "gemini", true);

    const restore = renderHook(() => useRestoreSkillBackup(), { wrapper });
    await act(() =>
      restore.result.current.mutateAsync({
        backupId: "b1",
        currentApp: "claude",
      }),
    );

    const del = renderHook(() => useDeleteSkillBackup(), { wrapper });
    await act(() => del.result.current.mutateAsync("b1"));

    const add = renderHook(() => useAddSkillRepo(), { wrapper });
    await act(() =>
      add.result.current.mutateAsync({
        owner: "o",
        name: "n",
        branch: "main",
        enabled: true,
      }),
    );

    const remove = renderHook(() => useRemoveSkillRepo(), { wrapper });
    await act(() =>
      remove.result.current.mutateAsync({ owner: "o", name: "n" }),
    );
    expect(skillsApi.removeRepo).toHaveBeenCalledWith("o", "n");

    expect(keys()).toEqual([
      INSTALLED,
      INSTALLED,
      ["skills", "backups"],
      ["skills", "backups"],
      ["skills", "repos"],
      DISCOVERABLE,
      ["skills", "repos"],
      DISCOVERABLE,
    ]);
  });

  it("only searches skills.sh once the query has two characters", async () => {
    skillsApi.searchSkillsSh.mockResolvedValue({ skills: [], total: 0 });
    const { wrapper } = createQueryWrapper();

    const { rerender } = renderHook(({ q }) => useSearchSkillsSh(q, 20, 0), {
      wrapper,
      initialProps: { q: "p" },
    });
    await new Promise((r) => setTimeout(r, 0));
    expect(skillsApi.searchSkillsSh).not.toHaveBeenCalled();

    rerender({ q: "pd" });
    await waitFor(() =>
      expect(skillsApi.searchSkillsSh).toHaveBeenCalledWith("pd", 20, 0),
    );
  });
});
