import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ diffSkillUpdate: vi.fn() }));

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return { ...actual, skillsApi: { ...actual.skillsApi, ...api } };
});

import { SkillLocalChangesDialog } from "@/components/skills/SkillLocalChangesDialog";

function renderDialog() {
  const onOverwrite = vi.fn();
  const onKeep = vi.fn();
  render(
    <SkillLocalChangesDialog
      skillId="owner/repo:my-skill"
      skillName="My Skill"
      onOverwrite={onOverwrite}
      onKeep={onKeep}
    />,
  );
  return { onOverwrite, onKeep };
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe("SkillLocalChangesDialog (CCS-412)", () => {
  it("offers overwrite, keep and diff", () => {
    const { onOverwrite, onKeep } = renderDialog();
    fireEvent.click(screen.getByText("skills.overwriteLocalChanges"));
    expect(onOverwrite).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByText("skills.localChangesDiff.keep"));
    expect(onKeep).toHaveBeenCalledTimes(1);
    expect(
      screen.getByText("skills.localChangesDiff.showDiff"),
    ).toBeInTheDocument();
    expect(api.diffSkillUpdate).not.toHaveBeenCalled();
  });

  it("shows a read-only unified diff per file", async () => {
    api.diffSkillUpdate.mockResolvedValue([
      {
        path: "SKILL.md",
        change: "modified",
        diff: "--- installed\n+++ update\n@@ -1,2 +1,2 @@\n # s\n-local edit\n+upstream\n",
        binary: false,
      },
      { path: "logo.png", change: "modified", diff: null, binary: true },
    ]);
    const { onOverwrite, onKeep } = renderDialog();
    fireEvent.click(screen.getByText("skills.localChangesDiff.showDiff"));
    await waitFor(() =>
      expect(api.diffSkillUpdate).toHaveBeenCalledWith("owner/repo:my-skill"),
    );
    const diff = await screen.findByTestId("skill-diff");
    expect(diff).toHaveTextContent("SKILL.md");
    expect(screen.getByText("-local edit")).toBeInTheDocument();
    expect(screen.getByText("+upstream")).toBeInTheDocument();
    expect(
      screen.getByText("skills.localChangesDiff.binary"),
    ).toBeInTheDocument();
    // Read-only: no editable controls in the diff.
    expect(diff.querySelector("textarea, input")).toBeNull();
    // Both decisions are still available after looking at the diff.
    expect(onOverwrite).not.toHaveBeenCalled();
    expect(onKeep).not.toHaveBeenCalled();
    expect(
      screen.getByText("skills.overwriteLocalChanges"),
    ).toBeInTheDocument();
  });

  it("shows the error when the diff cannot be loaded", async () => {
    api.diffSkillUpdate.mockRejectedValue(new Error("network down"));
    renderDialog();
    fireEvent.click(screen.getByText("skills.localChangesDiff.showDiff"));
    expect(await screen.findByText("network down")).toBeInTheDocument();
  });
});
