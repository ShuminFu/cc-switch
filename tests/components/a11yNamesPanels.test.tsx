import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import AgentsDefaultsPanel from "@/components/openclaw/AgentsDefaultsPanel";
import { BackupListSection } from "@/components/settings/BackupListSection";
import UnifiedSkillsPanel from "@/components/skills/UnifiedSkillsPanel";
import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";
import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";

// Remaining FEUX-13 controls not covered by a11yNames.test.tsx. Test i18n is
// initialised with empty resources (tests/setupTests.ts), so `t(key)` returns
// the key itself and `t(key, { defaultValue })` the default.

// Hook results must be referentially stable: these panels copy `data` into
// state in effects keyed on it.
const fixtures = vi.hoisted(() => ({
  agentsDefaults: {
    model: { primary: "p/main", fallbacks: ["p/fallback"] },
  },
  backups: [
    {
      filename: "db_backup_20260101_120000.db",
      sizeBytes: 2048,
      createdAt: "2026-01-01T12:00:00Z",
    },
  ],
  installedSkills: [
    {
      id: "skill-1",
      name: "Doc Skill",
      description: "Has docs",
      directory: "doc-skill",
      readmeUrl: "https://example.com/readme",
      apps: {
        claude: true,
        codex: false,
        gemini: false,
        opencode: false,
        openclaw: false,
        hermes: false,
      },
      installedAt: 1,
      updatedAt: 1,
    },
  ],
  emptyList: [],
  dailyFiles: [
    {
      filename: "2026-01-02.md",
      date: "2026-01-02",
      sizeBytes: 10,
      modifiedAt: 1,
      preview: "notes",
    },
  ],
}));

vi.mock("@/hooks/useOpenClaw", () => ({
  useOpenClawAgentsDefaults: () => ({
    data: fixtures.agentsDefaults,
    isLoading: false,
  }),
  useSaveOpenClawAgentsDefaults: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
}));

vi.mock("@/components/openclaw/hooks/useOpenClawModelOptions", () => ({
  useOpenClawModelOptions: () => ({
    options: fixtures.emptyList,
    isLoading: false,
  }),
}));

vi.mock("@/hooks/useBackupManager", () => ({
  useBackupManager: () => ({
    backups: fixtures.backups,
    isLoading: false,
    create: vi.fn(),
    isCreating: false,
    restore: vi.fn(),
    isRestoring: false,
    rename: vi.fn(),
    isRenaming: false,
    remove: vi.fn(),
    isDeleting: false,
  }),
}));

vi.mock("@/hooks/useSkills", () => {
  const mutation = () => ({ mutateAsync: vi.fn(), isPending: false });
  return {
    useInstalledSkills: () => ({
      data: fixtures.installedSkills,
      isLoading: false,
    }),
    useSkillBackups: () => ({
      data: fixtures.emptyList,
      refetch: vi.fn(),
      isFetching: false,
    }),
    useDeleteSkillBackup: mutation,
    useToggleSkillApp: mutation,
    useRestoreSkillBackup: mutation,
    useUninstallSkill: mutation,
    useScanUnmanagedSkills: () => ({
      data: fixtures.emptyList,
      refetch: vi.fn(),
    }),
    useImportSkillsFromApps: mutation,
    useInstallSkillsFromZip: mutation,
    useCheckSkillUpdates: () => ({
      data: fixtures.emptyList,
      refetch: vi.fn(),
      isFetching: false,
    }),
    useUpdateSkill: mutation,
  };
});

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    listDailyMemoryFiles: vi.fn().mockResolvedValue(fixtures.dailyFiles),
    searchDailyMemoryFiles: vi.fn().mockResolvedValue([]),
    readDailyMemoryFile: vi.fn().mockResolvedValue(""),
    writeDailyMemoryFile: vi.fn().mockResolvedValue(undefined),
    deleteDailyMemoryFile: vi.fn().mockResolvedValue(undefined),
    openDirectory: vi.fn().mockResolvedValue(undefined),
  },
}));

vi.mock("@/components/JsonEditor", () => ({
  default: () => <div data-testid="json-editor" />,
}));

vi.mock("@/components/MarkdownEditor", () => ({
  default: () => <div data-testid="markdown-editor" />,
}));

describe("icon-only controls have accessible names (panels)", () => {
  it("names the remove button of OpenClaw fallback model rows", async () => {
    render(<AgentsDefaultsPanel />);

    expect(
      await screen.findByRole("button", { name: "common.remove" }),
    ).toBeInTheDocument();
  });

  it("names the confirm/cancel buttons of the backup rename editor", () => {
    render(<BackupListSection onSettingsChange={vi.fn()} />);

    fireEvent.click(screen.getByTitle("Rename"));

    expect(
      screen.getByRole("button", { name: "common.confirm" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(
      screen.queryByRole("button", { name: "common.confirm" }),
    ).not.toBeInTheDocument();
  });

  it("names the secret toggle of the universal provider form", () => {
    render(
      <UniversalProviderFormModal isOpen onClose={vi.fn()} onSave={vi.fn()} />,
    );

    const toggle = screen.getByRole("button", { name: "common.showSecret" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(toggle);

    expect(
      screen.getByRole("button", { name: "common.hideSecret" }),
    ).toHaveAttribute("aria-pressed", "true");
  });

  it("names the installed skill docs link and reveals row actions on focus", () => {
    render(
      <UnifiedSkillsPanel onOpenDiscovery={vi.fn()} currentApp="claude" />,
    );

    expect(
      screen.getByRole("button", { name: "common.openDocs" }),
    ).toBeInTheDocument();

    const actions = screen.getByTitle("skills.uninstall").parentElement!;
    expect(actions).toHaveClass(
      "opacity-0",
      "group-hover:opacity-100",
      "group-focus-within:opacity-100",
    );
    expect(actions.closest(".group")).not.toBeNull();
  });

  it("names the daily memory search clear button and reveals the delete affordance on focus", async () => {
    // framer-motion measures layout via window.scrollTo, which jsdom lacks.
    const scrollToSpy = vi
      .spyOn(window, "scrollTo")
      .mockImplementation(() => {});
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);

    const row = await screen.findByRole("button", { name: /2026-01-02/ });
    expect(row).toHaveClass("group");
    const deleteAffordance = row.lastElementChild!;
    expect(deleteAffordance).toHaveClass(
      "opacity-0",
      "group-hover:opacity-100",
      "group-focus-within:opacity-100",
    );

    act(() => {
      fireEvent.keyDown(window, { key: "f", ctrlKey: true });
    });
    const searchInput = await screen.findByPlaceholderText(
      "workspace.dailyMemory.searchPlaceholder",
    );
    fireEvent.change(searchInput, { target: { value: "notes" } });

    const clear = screen.getByRole("button", { name: "common.clear" });
    fireEvent.click(clear);
    await waitFor(() => expect(searchInput).toHaveValue(""));
    scrollToSpy.mockRestore();
  });
});
