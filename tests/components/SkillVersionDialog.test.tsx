import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SkillVersionDialog } from "@/components/skills/SkillVersionDialog";
import type { InstalledSkill, SkillUpdateInfo } from "@/hooks/useSkills";

const m = vi.hoisted(() => ({
  pin: vi.fn(),
  changelog: vi.fn(),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock("@/hooks/useSkills", () => ({
  useSetSkillPin: () => ({ mutateAsync: m.pin, isPending: false }),
}));
vi.mock("@/lib/api/skills", () => ({
  skillsApi: { getChangelog: m.changelog },
}));
vi.mock("sonner", () => ({
  toast: { success: m.toastSuccess, error: m.toastError },
}));

const skill = {
  id: "o/r:pdf",
  name: "pdf",
  directory: "pdf",
  repoOwner: "o",
  repoName: "r",
  repoBranch: "main",
  apps: {},
  installedAt: 0,
  updatedAt: 0,
  commitSha: "0123456789abcdef0123456789abcdef01234567",
} as unknown as InstalledSkill;

describe("SkillVersionDialog (SKILL-F1)", () => {
  beforeEach(() => {
    for (const fn of Object.values(m)) fn.mockReset();
  });

  it("shows the installed commit and pins to a tag", async () => {
    m.pin.mockResolvedValue({ ...skill, pinnedRef: "v1.0.0" });
    render(<SkillVersionDialog skill={skill} onClose={vi.fn()} />);
    expect(screen.getByTestId("skill-commit")).toHaveTextContent("0123456");

    fireEvent.change(
      screen.getByPlaceholderText("skills.version.pinPlaceholder"),
      { target: { value: " v1.0.0 " } },
    );
    fireEvent.click(screen.getByText("skills.version.pin"));
    await waitFor(() =>
      expect(m.pin).toHaveBeenCalledWith({ id: skill.id, gitRef: "v1.0.0" }),
    );
    expect(m.toastSuccess).toHaveBeenCalled();
  });

  it("unpins a pinned skill", async () => {
    m.pin.mockResolvedValue({ ...skill, pinnedRef: null });
    render(
      <SkillVersionDialog
        skill={{ ...skill, pinnedRef: "v1.0.0" }}
        onClose={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByText("skills.version.unpin"));
    await waitFor(() =>
      expect(m.pin).toHaveBeenCalledWith({ id: skill.id, gitRef: null }),
    );
  });

  it("lists changed files of a pending update and loads the commit log", async () => {
    const update = {
      id: skill.id,
      name: "pdf",
      remoteHash: "x",
      locallyModified: false,
      currentCommit: skill.commitSha,
      remoteCommit: "fedcba9876543210fedcba9876543210fedcba98",
      changedFiles: [
        { path: "SKILL.md", change: "modified" },
        { path: "new.py", change: "added" },
      ],
    } as unknown as SkillUpdateInfo;
    m.changelog.mockResolvedValue({
      commits: [{ sha: "fedcba98", message: "feat: better tables" }],
      truncated: false,
      rateLimitRemaining: 57,
    });
    render(
      <SkillVersionDialog skill={skill} update={update} onClose={vi.fn()} />,
    );
    expect(screen.getByTestId("skill-changed-files")).toHaveTextContent(
      "new.py",
    );
    fireEvent.click(screen.getByText("skills.version.loadChangelog"));
    expect(await screen.findByText(/feat: better tables/)).toBeInTheDocument();
    expect(screen.getByText("skills.version.rateLimit")).toBeInTheDocument();
  });
});
