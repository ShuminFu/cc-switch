import { createRef } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { toast } from "sonner";

import {
  SkillsPage,
  getSkillsPageHeaderActions,
  type SkillsPageHandle,
} from "@/components/skills/SkillsPage";
import { CommandError } from "@/lib/api/invoke";
import type {
  DiscoverableSkill,
  SkillRepo,
  SkillsShDiscoverableSkill,
  SkillsShSearchResult,
} from "@/lib/api/skills";

const installMutateAsyncMock = vi.fn();
const addRepoMutateAsyncMock = vi.fn();
let discoverableSkillsMock: DiscoverableSkill[] = [];
let skillReposMock: SkillRepo[] = [];
const refetchDiscoverableMock = vi.fn();

// Stable cache so repeated renders see referentially-equal data.
// SkillsPage has `useEffect([skillsShResult, ...])` that calls setState — a
// fresh object every render would loop forever.
const searchCache = new Map<
  string,
  {
    data: SkillsShSearchResult | undefined;
    isLoading: boolean;
    isFetching: boolean;
    isPlaceholderData?: boolean;
  }
>();

const setSearchResult = (
  query: string,
  offset: number,
  result: SkillsShSearchResult | undefined,
  state: Partial<{
    isLoading: boolean;
    isFetching: boolean;
    isPlaceholderData: boolean;
  }> = {},
) => {
  searchCache.set(`${query}:${offset}`, {
    data: result,
    isLoading: false,
    isFetching: false,
    ...state,
  });
};

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/hooks/useSkills", () => ({
  useDiscoverableSkills: () => ({
    data: discoverableSkillsMock,
    isLoading: false,
    isFetching: false,
    refetch: refetchDiscoverableMock,
  }),
  useInstalledSkills: () => ({
    data: [],
    isLoading: false,
  }),
  useInstallSkill: () => ({
    mutateAsync: installMutateAsyncMock,
  }),
  useSkillRepos: () => ({
    data: skillReposMock,
    refetch: vi.fn(),
  }),
  useAddSkillRepo: () => ({
    mutateAsync: addRepoMutateAsyncMock,
  }),
  useRemoveSkillRepo: () => ({
    mutateAsync: vi.fn(),
  }),
  useSearchSkillsSh: (query: string, _limit: number, offset: number) => {
    const cached = searchCache.get(`${query}:${offset}`);
    if (cached) return cached;
    return { data: undefined, isLoading: false, isFetching: false };
  },
}));

const makeSkillsShSkill = (
  overrides: Partial<SkillsShDiscoverableSkill> = {},
): SkillsShDiscoverableSkill => ({
  key: "agent-browser:owner-a:repo-a",
  name: "Agent Browser",
  directory: "agent-browser",
  repoOwner: "owner-a",
  repoName: "repo-a",
  repoBranch: "main",
  installs: 100,
  readmeUrl: "https://example.com/a",
  ...overrides,
});

const makeDiscoverableSkill = (
  overrides: Partial<DiscoverableSkill> = {},
): DiscoverableSkill => ({
  key: "repo-skill:owner-a:repo-a",
  name: "Repo Skill",
  description: "Skill from a configured repository",
  directory: "repo-skill",
  readmeUrl: "https://example.com/repo-skill",
  repoOwner: "owner-a",
  repoName: "repo-a",
  repoBranch: "main",
  ...overrides,
});

const makeSkillRepo = (overrides: Partial<SkillRepo> = {}): SkillRepo => ({
  owner: "owner-a",
  name: "repo-a",
  branch: "main",
  enabled: true,
  ...overrides,
});

describe("SkillsPage - skills.sh install (regression)", () => {
  beforeEach(() => {
    installMutateAsyncMock.mockReset();
    installMutateAsyncMock.mockResolvedValue({});
    discoverableSkillsMock = [];
    skillReposMock = [];
    refetchDiscoverableMock.mockReset();
    searchCache.clear();
  });

  it("installs the second skill when two results share the same directory", async () => {
    const first = makeSkillsShSkill({
      key: "agent-browser:owner-a:repo-a",
      name: "Agent Browser A",
      repoOwner: "owner-a",
      repoName: "repo-a",
    });
    const second = makeSkillsShSkill({
      key: "agent-browser:owner-b:repo-b",
      name: "Agent Browser B",
      repoOwner: "owner-b",
      repoName: "repo-b",
    });

    setSearchResult("agent", 0, {
      skills: [first, second],
      totalCount: 2,
      query: "agent",
    });

    const ref = createRef<SkillsPageHandle>();
    render(<SkillsPage ref={ref} initialApp="claude" />);

    const user = userEvent.setup();

    // Switch to skills.sh source
    await user.click(screen.getByRole("button", { name: /skills\.sh/i }));

    // Type a query and submit
    const input = screen.getByPlaceholderText(
      "skills.skillssh.searchPlaceholder",
    );
    await user.type(input, "agent");
    await user.click(screen.getByRole("button", { name: "skills.search" }));

    // Wait for both cards to render
    await waitFor(() => {
      expect(screen.getByText("Agent Browser A")).toBeInTheDocument();
      expect(screen.getByText("Agent Browser B")).toBeInTheDocument();
    });

    // Click install on the SECOND card (Agent Browser B)
    const secondCard = screen
      .getByText("Agent Browser B")
      .closest("div.glass-card");
    expect(secondCard).not.toBeNull();
    const installButton = secondCard!.querySelector(
      "button:last-of-type",
    ) as HTMLButtonElement;
    expect(installButton).not.toBeNull();
    await user.click(installButton);

    // Verify the SECOND skill was passed to the install mutation, not the first
    await waitFor(() => {
      expect(installMutateAsyncMock).toHaveBeenCalledTimes(1);
    });
    const callArgs = installMutateAsyncMock.mock.calls[0][0];
    expect(callArgs.skill.repoOwner).toBe("owner-b");
    expect(callArgs.skill.repoName).toBe("repo-b");
    expect(callArgs.skill.name).toBe("Agent Browser B");
  });

  it("keeps skills.sh results when submitting the same query again", async () => {
    const figmaSkill = makeSkillsShSkill({
      key: "figma-use:figma:mcp-server-guide",
      name: "figma-use",
      directory: "figma-use",
      repoOwner: "figma",
      repoName: "mcp-server-guide",
    });

    setSearchResult("figma", 0, {
      skills: [figmaSkill],
      totalCount: 1,
      query: "figma",
    });

    render(<SkillsPage initialApp="claude" />);
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: /skills\.sh/i }));
    const input = screen.getByPlaceholderText(
      "skills.skillssh.searchPlaceholder",
    );
    await user.type(input, "figma");

    const searchButton = screen.getByRole("button", {
      name: "skills.search",
    });
    await user.click(searchButton);

    await waitFor(() => {
      expect(screen.getByText("figma-use")).toBeInTheDocument();
    });

    await user.click(searchButton);

    expect(screen.getByText("figma-use")).toBeInTheDocument();
  });

  it("shows the skills.sh loading state while a new query is fetching", async () => {
    const figmaSkill = makeSkillsShSkill({
      key: "figma-use:figma:mcp-server-guide",
      name: "figma-use",
      directory: "figma-use",
      repoOwner: "figma",
      repoName: "mcp-server-guide",
    });

    setSearchResult("figma", 0, {
      skills: [figmaSkill],
      totalCount: 1,
      query: "figma",
    });
    setSearchResult("react", 0, undefined, { isFetching: true });

    render(<SkillsPage initialApp="claude" />);
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: /skills\.sh/i }));
    const input = screen.getByPlaceholderText(
      "skills.skillssh.searchPlaceholder",
    );
    await user.type(input, "figma");

    const searchButton = screen.getByRole("button", {
      name: "skills.search",
    });
    await user.click(searchButton);

    await waitFor(() => {
      expect(screen.getByText("figma-use")).toBeInTheDocument();
    });

    await user.clear(input);
    await user.type(input, "react");
    await user.click(searchButton);

    expect(screen.getByText("skills.skillssh.loading")).toBeInTheDocument();
  });

  it("reports the effective skills.sh source to parent chrome", async () => {
    const onSourceChange = vi.fn();

    render(<SkillsPage initialApp="claude" onSourceChange={onSourceChange} />);

    await waitFor(() => {
      expect(onSourceChange).toHaveBeenCalledWith("skillssh");
    });
  });

  it("keeps the repository source when configured repositories return no discoverable skills", async () => {
    skillReposMock = [makeSkillRepo()];
    const onSourceChange = vi.fn();

    render(<SkillsPage initialApp="claude" onSourceChange={onSourceChange} />);

    await waitFor(() => {
      expect(onSourceChange).toHaveBeenCalledWith("repos");
    });
    expect(
      screen.getByPlaceholderText("skills.searchPlaceholder"),
    ).toBeVisible();
  });

  it("can switch back to repository results after discoverable skills refresh", async () => {
    const onSourceChange = vi.fn();
    const user = userEvent.setup();
    const { rerender } = render(
      <SkillsPage initialApp="claude" onSourceChange={onSourceChange} />,
    );

    await waitFor(() => {
      expect(onSourceChange).toHaveBeenCalledWith("skillssh");
    });

    await user.click(screen.getByRole("button", { name: /skills\.sh/i }));

    discoverableSkillsMock = [makeDiscoverableSkill()];
    skillReposMock = [makeSkillRepo()];
    rerender(
      <SkillsPage initialApp="claude" onSourceChange={onSourceChange} />,
    );

    await user.click(
      screen.getByRole("button", { name: "skills.searchSource.repos" }),
    );

    expect(screen.getByText("Repo Skill")).toBeInTheDocument();
    expect(onSourceChange).toHaveBeenCalledWith("repos");
  });

  it("exposes repository-only header actions for the parent chrome", () => {
    expect(
      getSkillsPageHeaderActions("repos").map((action) => action.key),
    ).toEqual(["refresh-repos", "manage-repos"]);
    expect(
      getSkillsPageHeaderActions("skillssh").map((action) => action.key),
    ).toEqual(["manage-repos"]);
  });
});

describe("SkillsPage - skills.sh search ignores IME Enter (CCS-277)", () => {
  beforeEach(() => {
    discoverableSkillsMock = [];
    skillReposMock = [];
    searchCache.clear();
  });

  it("searches on a plain Enter but not on the Enter that commits an IME candidate", async () => {
    setSearchResult("agent", 0, {
      skills: [makeSkillsShSkill({ name: "Agent Browser A" })],
      totalCount: 1,
      query: "agent",
    });
    render(<SkillsPage ref={createRef()} initialApp="claude" />);
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /skills\.sh/i }));
    const input = screen.getByPlaceholderText(
      "skills.skillssh.searchPlaceholder",
    );
    fireEvent.change(input, { target: { value: "agent" } });

    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
    expect(screen.queryByText("Agent Browser A")).not.toBeInTheDocument();

    fireEvent.keyDown(input, { key: "Enter" });
    expect(await screen.findByText("Agent Browser A")).toBeInTheDocument();
  });
});

describe("SkillsPage - adding a repository (CCS-280)", () => {
  beforeEach(() => {
    discoverableSkillsMock = [];
    skillReposMock = [];
    searchCache.clear();
    addRepoMutateAsyncMock.mockReset().mockResolvedValue(true);
    refetchDiscoverableMock.mockReset().mockResolvedValue({
      isError: false,
      data: [],
    });
  });

  const openRepoManager = () => {
    const ref = createRef<SkillsPageHandle>();
    render(<SkillsPage ref={ref} initialApp="claude" />);
    act(() => ref.current?.openRepoManager());
    return {
      url: screen.getByLabelText("skills.repo.url"),
      branch: screen.getByLabelText("skills.repo.branch"),
      add: screen.getByRole("button", { name: "skills.repo.add" }),
    };
  };

  it("keeps the inputs and shows the backend message when the add fails", async () => {
    // Tauri rejects with the command's String error.
    addRepoMutateAsyncMock.mockRejectedValue("invalid branch name: a b");
    const { url, branch, add } = openRepoManager();
    fireEvent.change(url, { target: { value: "owner-b/repo-b" } });
    fireEvent.change(branch, { target: { value: "a b" } });

    fireEvent.click(add);

    expect(
      await screen.findByText("invalid branch name: a b"),
    ).toBeInTheDocument();
    expect(url).toHaveValue("owner-b/repo-b");
    expect(branch).toHaveValue("a b");
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("disables Add while the request runs and adds once", async () => {
    let finish!: (value: boolean) => void;
    addRepoMutateAsyncMock.mockReturnValue(
      new Promise<boolean>((res) => (finish = res)),
    );
    const { url, add } = openRepoManager();
    fireEvent.change(url, { target: { value: "owner-b/repo-b" } });

    fireEvent.click(add);
    fireEvent.click(add);

    expect(add).toBeDisabled();
    expect(addRepoMutateAsyncMock).toHaveBeenCalledTimes(1);

    await act(async () => {
      finish(true);
    });
    expect(add).toBeEnabled();
    expect(url).toHaveValue("");
  });

  it("reports the detected skill count after a successful add", async () => {
    refetchDiscoverableMock.mockResolvedValue({
      isError: false,
      data: [
        makeDiscoverableSkill({ repoOwner: "owner-b", repoName: "repo-b" }),
      ],
    });
    const { url, add } = openRepoManager();
    fireEvent.change(url, { target: { value: "owner-b/repo-b" } });

    fireEvent.click(add);

    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith("skills.repo.addSuccess", {
        closeButton: true,
      }),
    );
    expect(refetchDiscoverableMock).toHaveBeenCalledWith({
      throwOnError: true,
    });
  });

  it("does not claim 0 skills when discovery fails after the add", async () => {
    // Like react-query's refetch: resolves with the error unless throwOnError.
    refetchDiscoverableMock.mockImplementation(
      async (options?: { throwOnError?: boolean }) => {
        if (options?.throwOnError) throw "github rate limited";
        return { isError: true, error: "github rate limited", data: [] };
      },
    );
    const { url, add } = openRepoManager();
    fireEvent.change(url, { target: { value: "owner-b/repo-b" } });

    fireEvent.click(add);

    await waitFor(() =>
      expect(toast.warning).toHaveBeenCalledWith(
        "skills.repo.addSuccessDiscoveryFailed",
        { description: "github rate limited", closeButton: true },
      ),
    );
    expect(toast.success).not.toHaveBeenCalled();
    // The repository was added, so the form is cleared.
    expect(url).toHaveValue("");
  });

  it.each([
    ["an Error", new Error("github rate limited")],
    [
      "a CommandError",
      new CommandError("discover_available_skills", "github rate limited"),
    ],
  ])(
    "shows only the message when discovery fails with %s (CCS-280 follow-up)",
    async (_label, failure) => {
      refetchDiscoverableMock.mockImplementation(
        async (options?: { throwOnError?: boolean }) => {
          if (options?.throwOnError) throw failure;
          return { isError: true, error: failure, data: [] };
        },
      );
      const { url, add } = openRepoManager();
      fireEvent.change(url, { target: { value: "owner-b/repo-b" } });

      fireEvent.click(add);

      await waitFor(() =>
        expect(toast.warning).toHaveBeenCalledWith(
          "skills.repo.addSuccessDiscoveryFailed",
          { description: "github rate limited", closeButton: true },
        ),
      );
    },
  );

  it.each([
    ["https://github.com/owner-b/repo-b/", "main"],
    ["https://github.com/owner-b/repo-b.git", "main"],
    ["https://github.com/owner-b/repo-b/tree/dev", "dev"],
    ["https://github.com/owner-b/repo-b/tree/feature/x", "feature/x"],
  ])("accepts %s", async (input, expectedBranch) => {
    const { url, add } = openRepoManager();
    fireEvent.change(url, { target: { value: input } });

    fireEvent.click(add);

    await waitFor(() =>
      expect(addRepoMutateAsyncMock).toHaveBeenCalledWith({
        owner: "owner-b",
        name: "repo-b",
        branch: expectedBranch,
        enabled: true,
      }),
    );
    expect(
      screen.queryByText("skills.repo.invalidUrl"),
    ).not.toBeInTheDocument();
  });
});
