import { createRef, type ReactElement, type ReactNode } from "react";
import {
  act,
  fireEvent,
  render as renderWithoutQueryClient,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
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
import { skillKeys } from "@/lib/query/keys";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

const installMutateAsyncMock = vi.fn();
const addRepoMutateAsyncMock = vi.fn();
let discoverableSkillsMock: DiscoverableSkill[] = [];
let skillReposMock: SkillRepo[] = [];
const refetchDiscoverableMock = vi.fn();

// The real useSearchSkillsSh runs against a mocked `search_skills_sh`
// command. A reply is the result, a promise the test settles, or a function of
// the requested page.
type SearchReply =
  | SkillsShSearchResult
  | Promise<SkillsShSearchResult>
  | ((offset: number, limit: number) => SkillsShSearchResult | string);
const searchReplies = new Map<string, SearchReply>();
let searchRequests: Array<{ query: string; offset: number }> = [];

const setSearchResult = (
  query: string,
  offset: number,
  result: SearchReply,
) => {
  searchReplies.set(`${query}:${offset}`, result);
};

/**
 * Serves every page of `query` from `catalog`, like the skills.sh API. The
 * backend drops results that are not on GitHub after paging, so `keep` can
 * shrink a page, or empty it, while `totalCount` still counts every result.
 */
const serveCatalog = (
  query: string,
  catalog: () => SkillsShDiscoverableSkill[] | string,
  keep: (skill: SkillsShDiscoverableSkill) => boolean = () => true,
) => {
  searchReplies.set(query, (offset, limit) => {
    const skills = catalog();
    if (typeof skills === "string") return skills;
    return {
      skills: skills.slice(offset, offset + limit).filter(keep),
      totalCount: skills.length,
      query,
    };
  });
};

let queryClient: QueryClient;

beforeEach(() => {
  queryClient = createTestQueryClient();
  searchReplies.clear();
  searchRequests = [];
  server.use(
    http.post(`${TAURI_ENDPOINT}/search_skills_sh`, async ({ request }) => {
      const { query, limit, offset } = (await request.json()) as {
        query: string;
        limit: number;
        offset: number;
      };
      searchRequests.push({ query, offset });
      const reply =
        searchReplies.get(`${query}:${offset}`) ?? searchReplies.get(query);
      const result =
        typeof reply === "function" ? reply(offset, limit) : await reply;
      if (result === undefined || typeof result === "string") {
        return HttpResponse.text(result ?? `no reply for ${query}`, {
          status: 500,
        });
      }
      return HttpResponse.json(result);
    }),
  );
});

const QueryWrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
);

const render = (ui: ReactElement) =>
  renderWithoutQueryClient(ui, { wrapper: QueryWrapper });

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/hooks/useSkills", async (importOriginal) => ({
  useSearchSkillsSh: (
    await importOriginal<typeof import("@/hooks/useSkills")>()
  ).useSearchSkillsSh,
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
    // Never answered: the search stays in flight.
    setSearchResult("react", 0, new Promise<SkillsShSearchResult>(() => {}));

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

describe("SkillsPage - skills.sh pages and failures (CCS-287)", () => {
  beforeEach(() => {
    discoverableSkillsMock = [];
    skillReposMock = [];
  });

  // By default a full first page (20) and 5 more results.
  const makeCatalog = (length = 25) =>
    Array.from({ length }, (_, i) =>
      makeSkillsShSkill({
        key: `skill-${i}:owner:repo`,
        name: `Skill ${i}`,
        directory: `skill-${i}`,
        installs: 1000 - i,
      }),
    );

  const searchFor = async (query: string) => {
    const user = userEvent.setup();
    render(<SkillsPage initialApp="claude" />);
    await user.click(screen.getByRole("button", { name: /skills\.sh/i }));
    await user.type(
      screen.getByPlaceholderText("skills.skillssh.searchPlaceholder"),
      query,
    );
    await user.click(screen.getByRole("button", { name: "skills.search" }));
    return user;
  };

  const shownSkills = () =>
    screen.queryAllByText(/^Skill \d+$/).map((card) => card.textContent);

  const loadMoreButton = () =>
    screen.queryByRole("button", { name: "skills.skillssh.loadMore" });

  it("loads more pages without repeating results", async () => {
    const catalog = makeCatalog();
    serveCatalog("agent", () => catalog);
    const user = await searchFor("agent");
    await waitFor(() => expect(shownSkills()).toHaveLength(20));

    await user.click(loadMoreButton()!);

    await waitFor(() => expect(shownSkills()).toHaveLength(25));
    expect(shownSkills()).toEqual(catalog.map((skill) => skill.name));
    expect(loadMoreButton()).not.toBeInTheDocument();
  });

  it("pages by offset when the backend drops results from a page (CCS-287 follow-up)", async () => {
    // Two results on the first page and the whole second page are not on
    // GitHub, so the backend leaves them out after paging.
    const catalog = makeCatalog(50);
    const onGitHub = (skill: SkillsShDiscoverableSkill) => {
      const i = Number(skill.directory.slice("skill-".length));
      return i !== 3 && i !== 7 && (i < 20 || i >= 40);
    };
    serveCatalog("agent", () => catalog, onGitHub);
    const expected = catalog.filter(onGitHub).map((skill) => skill.name);
    const user = await searchFor("agent");
    await waitFor(() => expect(shownSkills()).toHaveLength(18));

    // The second page is empty after filtering, but more results remain.
    await user.click(loadMoreButton()!);
    await waitFor(() => expect(searchRequests).toHaveLength(2));
    await waitFor(() => expect(loadMoreButton()).toBeEnabled());
    expect(shownSkills()).toHaveLength(18);

    await user.click(loadMoreButton()!);
    await waitFor(() => expect(shownSkills()).toHaveLength(28));
    expect(shownSkills()).toEqual(expected);
    expect(loadMoreButton()).not.toBeInTheDocument();

    // A refetch reloads the same pages, the empty one included.
    await act(async () => {
      await queryClient.invalidateQueries({ queryKey: skillKeys.all });
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(shownSkills()).toEqual(expected);
    expect(searchRequests.map((request) => request.offset)).toEqual([
      0, 20, 40, 0, 20, 40,
    ]);
  });

  it("keeps each loaded result once when a refetch returns changed data", async () => {
    let catalog = makeCatalog();
    serveCatalog("agent", () => catalog);
    const user = await searchFor("agent");
    await waitFor(() => expect(shownSkills()).toHaveLength(20));
    await user.click(loadMoreButton()!);
    await waitFor(() => expect(shownSkills()).toHaveLength(25));

    // New install counts move Skill 20 up to the first page and Skill 19
    // down to the second.
    catalog = [
      ...catalog.slice(0, 19),
      { ...catalog[20], installs: 5000 },
      { ...catalog[19], installs: 1 },
      ...catalog.slice(21),
    ];
    // What a `profile-applied` event does.
    await act(async () => {
      await queryClient.invalidateQueries({ queryKey: skillKeys.all });
      await new Promise((resolve) => setTimeout(resolve, 20));
    });

    expect(shownSkills()).toEqual(catalog.map((skill) => skill.name));
    expect(screen.getByText((5000).toLocaleString())).toBeInTheDocument();
  });

  it.each(["the Retry button", "searching again"])(
    "shows a failed search as an error and retries with %s",
    async (retryWith) => {
      let failure: string | null = "skills.sh is unreachable";
      serveCatalog("agent", () => failure ?? makeCatalog().slice(0, 3));
      const user = await searchFor("agent");

      const alert = await screen.findByRole("alert");
      expect(alert).toHaveTextContent("skills.skillssh.error");
      expect(alert).toHaveTextContent("skills.sh is unreachable");
      expect(
        screen.queryByText("skills.skillssh.noResults"),
      ).not.toBeInTheDocument();

      failure = null;
      await user.click(
        retryWith === "the Retry button"
          ? within(alert).getByRole("button", { name: "common.retry" })
          : screen.getByRole("button", { name: "skills.search" }),
      );

      await waitFor(() =>
        expect(shownSkills()).toEqual(["Skill 0", "Skill 1", "Skill 2"]),
      );
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    },
  );

  it("keeps the loaded results and retries the page when loading more fails", async () => {
    const catalog = makeCatalog();
    serveCatalog("agent", () => catalog);
    let failure: string | null = "rate limited";
    setSearchResult("agent", 20, () =>
      failure
        ? failure
        : { skills: catalog.slice(20), totalCount: 25, query: "agent" },
    );
    const user = await searchFor("agent");
    await waitFor(() => expect(shownSkills()).toHaveLength(20));

    await user.click(loadMoreButton()!);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("rate limited");
    expect(shownSkills()).toHaveLength(20);
    expect(loadMoreButton()).not.toBeInTheDocument();

    failure = null;
    await user.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );

    await waitFor(() => expect(shownSkills()).toHaveLength(25));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(searchRequests.map((request) => request.offset)).toEqual([
      0, 20, 20,
    ]);
  });
});

describe("SkillsPage - adding a repository (CCS-280)", () => {
  beforeEach(() => {
    discoverableSkillsMock = [];
    skillReposMock = [];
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
    // A folder URL: the folder is not part of the branch.
    ["https://github.com/owner-b/repo-b/tree/main/skills", "main"],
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

  it("fills the branch from a /tree/ URL and takes a corrected one with a slash (CCS-280 follow-up)", async () => {
    const { url, branch, add } = openRepoManager();

    fireEvent.change(url, {
      target: { value: "https://github.com/owner-b/repo-b/tree/feature/x" },
    });

    // The first segment is shown, with a note that the rest may belong to it.
    expect(branch).toHaveValue("feature");
    expect(branch).toHaveAccessibleDescription("skills.repo.branchFromUrl");

    fireEvent.change(branch, { target: { value: "feature/x" } });
    expect(
      screen.queryByText("skills.repo.branchFromUrl"),
    ).not.toBeInTheDocument();
    fireEvent.click(add);

    await waitFor(() =>
      expect(addRepoMutateAsyncMock).toHaveBeenCalledWith({
        owner: "owner-b",
        name: "repo-b",
        branch: "feature/x",
        enabled: true,
      }),
    );
  });

  it("keeps a typed branch when a /tree/ URL is pasted (CCS-280 follow-up)", async () => {
    const { url, branch, add } = openRepoManager();
    fireEvent.change(branch, { target: { value: "dev" } });

    fireEvent.change(url, {
      target: { value: "https://github.com/owner-b/repo-b/tree/main/skills" },
    });
    expect(branch).toHaveValue("dev");
    fireEvent.click(add);

    await waitFor(() =>
      expect(addRepoMutateAsyncMock).toHaveBeenCalledWith(
        expect.objectContaining({ branch: "dev" }),
      ),
    );
  });
});
