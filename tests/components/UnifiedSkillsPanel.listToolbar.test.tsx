// UX-07: installed skills — search and bulk enable/disable per app.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import UnifiedSkillsPanel from "@/components/skills/UnifiedSkillsPanel";

const toggleSkillAppMock = vi.hoisted(() => vi.fn());
const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

const skill = (
  id: string,
  name: string,
  extra: Record<string, unknown> = {},
) => ({
  id,
  name,
  directory: id,
  apps: { claude: false, codex: false },
  installedAt: 0,
  updatedAt: 0,
  ...extra,
});

const installed = vi.hoisted(() => ({ data: [] as unknown[] }));
installed.data = [
  skill("pdf", "PDF Tools", { description: "Read and write PDFs" }),
  skill("git", "Git Helper", { repoOwner: "acme", repoName: "git-skills" }),
  skill("docs", "Docs", { apps: { claude: true, codex: false } }),
];

vi.mock("@/hooks/useSkills", () => {
  const query = { data: [], refetch: vi.fn(), isFetching: false };
  const mutation = { mutateAsync: vi.fn(), isPending: false };
  return {
    useInstalledSkills: () => ({ data: installed.data, isLoading: false }),
    useSkillBackups: () => query,
    useDeleteSkillBackup: () => mutation,
    useToggleSkillApp: () => ({ mutateAsync: toggleSkillAppMock }),
    useRestoreSkillBackup: () => mutation,
    useUninstallSkill: () => mutation,
    useScanUnmanagedSkills: () => query,
    useImportSkillsFromApps: () => mutation,
    useInstallSkillsFromZip: () => mutation,
    useCheckSkillUpdates: () => query,
    useUpdateSkill: () => mutation,
  };
});

function renderPanel() {
  render(<UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />);
}

describe("UnifiedSkillsPanel list toolbar", () => {
  it("searches name, description and repo", () => {
    renderPanel();
    const search = screen.getByRole("searchbox", {
      name: "list.searchSkills",
    });
    fireEvent.change(search, { target: { value: "pdfs" } });
    expect(screen.getByText("PDF Tools")).toBeInTheDocument();
    expect(screen.queryByText("Git Helper")).not.toBeInTheDocument();
    fireEvent.change(search, { target: { value: "acme/git" } });
    expect(screen.getByText("Git Helper")).toBeInTheDocument();
    expect(screen.queryByText("PDF Tools")).not.toBeInTheDocument();
  });

  it("bulk-disables the selected skills for one app, skipping ones already off", async () => {
    toggleSkillAppMock.mockResolvedValue(undefined);
    renderPanel();
    fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: /list\.disableIn/ }));
    fireEvent.click((await screen.findAllByRole("menuitem"))[0]);
    await waitFor(() => expect(toggleSkillAppMock).toHaveBeenCalledTimes(1));
    expect(toggleSkillAppMock).toHaveBeenCalledWith({
      id: "docs",
      app: "claude",
      enabled: false,
    });
  });

  it("selection only covers rows visible under the current search", () => {
    renderPanel();
    fireEvent.change(screen.getByRole("searchbox"), {
      target: { value: "pdf" },
    });
    fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
    expect(screen.getAllByRole("checkbox", { checked: true })).toHaveLength(2);
  });
});
