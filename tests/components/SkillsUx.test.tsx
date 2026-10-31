import { createRef } from "react";
import {
  act,
  render,
  screen,
  fireEvent,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, it, expect, vi } from "vitest";
import { SkillCard } from "@/components/skills/SkillCard";
import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import { createTestQueryClient } from "../utils/testQueryClient";
import { mockInvoke } from "../msw/invokeRecorder";

const toastMock = vi.hoisted(() => ({
  error: vi.fn(),
  success: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue ?? key,
    i18n: { language: "en" },
  }),
}));

describe("SkillCard (FE-UI-33)", () => {
  it("shows installed skills as installed instead of an Uninstall that only toasts", () => {
    render(
      <SkillCard
        skill={{
          key: "k",
          name: "Writer",
          description: "",
          directory: "writer",
          repoOwner: "o",
          repoName: "r",
          repoBranch: "main",
          installed: true,
        }}
        onInstall={vi.fn()}
      />,
    );
    expect(screen.queryByText("skills.uninstall")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /skills.installed/ }),
    ).toBeDisabled();
  });
});

describe("Update all skills (FE-UI-33)", () => {
  it("reports failures in one summary toast", async () => {
    const skill = (id: string) => ({
      id,
      name: id,
      directory: id,
      apps: { claude: true },
      installedAt: 0,
      updatedAt: 0,
    });
    mockInvoke({
      get_installed_skills: [skill("a"), skill("b"), skill("c")],
      get_skill_backups: [],
      scan_unmanaged_skills: [],
      check_skill_updates: [
        { id: "a", name: "a" },
        { id: "b", name: "b" },
        { id: "c", name: "c" },
      ],
      update_skill: ({ id }: Record<string, unknown>) => {
        if (id !== "a") throw new Error(`fail ${id}`);
        return skill("a");
      },
    });
    // Upstream moved "check updates" to the page header; it calls the
    // panel's imperative handle.
    const ref = createRef<UnifiedSkillsPanelHandle>();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedSkillsPanel
          ref={ref}
          onOpenDiscovery={vi.fn()}
          currentApp="claude"
        />
      </QueryClientProvider>,
    );

    await screen.findByText("a");
    await act(async () => {
      ref.current?.checkUpdates();
    });
    const updateAll = await screen.findByText("skills.updateAll");
    await waitFor(() => expect(updateAll.closest("button")).toBeEnabled());
    fireEvent.click(updateAll);

    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "skills.updateFailed",
        expect.objectContaining({
          description: expect.stringContaining("fail b"),
        }),
      ),
    );
    const failureToasts = toastMock.error.mock.calls.filter(
      ([title]) => title === "skills.updateFailed",
    );
    expect(failureToasts).toHaveLength(1);
    expect(failureToasts[0][1].description).toContain("fail c");
  });
});

describe("Skill uninstall warnings and unmanaged conflicts (SVC-38, SVC-45)", () => {
  const skill = {
    id: "a",
    name: "Alpha",
    directory: "alpha",
    apps: { claude: true },
    installedAt: 0,
    updatedAt: 0,
  };

  it("shows cleanup warnings returned by the uninstall", async () => {
    toastMock.warning.mockReset();
    const api = mockInvoke({
      get_installed_skills: [skill],
      get_skill_backups: [],
      scan_unmanaged_skills: [],
      // An available update pins the Uninstall action next to Update.
      check_skill_updates: [{ id: "a", name: "Alpha" }],
      uninstall_skill_unified: {
        backupPath: "/b/alpha",
        warnings: ["/home/u/.codex/skills/alpha: permission denied"],
      },
    });
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedSkillsPanel onOpenDiscovery={vi.fn()} currentApp="claude" />
      </QueryClientProvider>,
    );
    await screen.findByText("Alpha");
    fireEvent.click(screen.getByText("skills.checkUpdates"));
    fireEvent.click(
      await screen.findByRole("button", { name: "skills.uninstall" }),
    );
    const dialog = await screen.findByRole("dialog");
    const buttons = Array.from(dialog.querySelectorAll("button"));
    fireEvent.click(buttons[buttons.length - 1]);

    await waitFor(() =>
      expect(api.callsTo("uninstall_skill_unified")).toHaveLength(1),
    );
    await waitFor(() =>
      expect(toastMock.warning).toHaveBeenCalledWith(
        expect.stringContaining("could not be removed"),
        expect.objectContaining({
          description: expect.stringContaining("permission denied"),
        }),
      ),
    );
  });

  it("marks unmanaged skills that clash with a managed one", async () => {
    mockInvoke({
      get_installed_skills: [],
      get_skill_backups: [],
      check_skill_updates: [],
      scan_unmanaged_skills: [
        {
          directory: "alpha",
          name: "Alpha (local)",
          foundIn: ["codex"],
          path: "/home/u/.codex/skills/alpha",
          conflict: true,
        },
        {
          directory: "beta",
          name: "Beta",
          foundIn: ["claude"],
          path: "/home/u/.claude/skills/beta",
        },
      ],
    });
    const ref = createRef<UnifiedSkillsPanelHandle>();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedSkillsPanel
          ref={ref}
          onOpenDiscovery={vi.fn()}
          currentApp="claude"
        />
      </QueryClientProvider>,
    );
    await act(async () => {
      await ref.current?.openImport();
    });
    await screen.findByText("Alpha (local)");
    expect(screen.getAllByText("Name conflict")).toHaveLength(1);
  });
});
