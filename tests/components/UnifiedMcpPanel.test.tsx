import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import type { McpServer, McpServerSpec } from "@/types";

let serversState: Record<string, McpServer> = {};

vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({ data: serversState, isLoading: false }),
  useToggleMcpApp: () => ({ mutateAsync: vi.fn() }),
  useDeleteMcpServer: () => ({ mutateAsync: vi.fn() }),
  useImportMcpFromApps: () => ({ mutateAsync: vi.fn() }),
}));

vi.mock("@/components/mcp/McpFormModal", () => ({ default: () => null }));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const makeServer = (
  id: string,
  spec: McpServerSpec,
  extra: Partial<McpServer> = {},
): McpServer => ({
  id,
  name: id,
  server: spec,
  apps: {
    claude: true,
    codex: false,
    gemini: false,
    opencode: false,
    openclaw: false,
    hermes: false,
  },
  ...extra,
});

const toMap = (servers: McpServer[]) =>
  Object.fromEntries(servers.map((server) => [server.id, server]));

const SERVERS: McpServer[] = [
  makeServer("my-github", { command: "npx" }, { name: "GitHub" }),
  makeServer(
    "my-tools",
    { command: "gitlab-mcp" },
    { name: "Tools", description: "Issue tracker" },
  ),
  makeServer(
    "my-remote",
    { type: "sse", url: "https://git.example.com/sse" },
    { name: "Remote" },
  ),
  makeServer(
    "my-notes",
    { command: "uvx" },
    { name: "Notes", tags: ["gitops"] },
  ),
  makeServer(
    "my-clock",
    { command: "npx" },
    { name: "Clock", description: "Track time in Git commits" },
  ),
  makeServer(
    "my-browser",
    { type: "http", url: "https://browser.example.com" },
    { name: "Browser" },
  ),
  makeServer("my-sqlite", { command: "uvx" }, { name: "SQLite" }),
];

const ALL_NAMES = SERVERS.map((server) => server.name);
const GIT_NAMES = ["GitHub", "Tools", "Remote", "Notes", "Clock"];

const renderPanel = () =>
  render(<UnifiedMcpPanel onOpenChange={() => undefined} />);

const searchBox = () =>
  screen.getByRole("textbox", { name: "mcp.searchPlaceholder" });

const expectVisibleNames = (visible: string[]) => {
  for (const name of ALL_NAMES) {
    if (visible.includes(name)) {
      expect(screen.getByText(name)).toBeInTheDocument();
    } else {
      expect(screen.queryByText(name)).not.toBeInTheDocument();
    }
  }
};

describe("UnifiedMcpPanel search", () => {
  beforeEach(() => {
    serversState = toMap(SERVERS);
  });

  it("filters servers by id, name, description, tags, command and url", async () => {
    const user = userEvent.setup();
    renderPanel();
    expectVisibleNames(ALL_NAMES);

    await user.type(searchBox(), "git");

    expectVisibleNames(GIT_NAMES);
    // The header count stays the total.
    expect(screen.getByText("mcp.serverCount")).toBeInTheDocument();
  });

  it("requires every term to match", async () => {
    const user = userEvent.setup();
    renderPanel();

    await user.type(searchBox(), "git npx");

    expectVisibleNames(["GitHub", "Clock"]);
  });

  it("searches the preset tags shown for servers without their own tags", async () => {
    serversState = toMap([
      ...SERVERS,
      makeServer("fetch", { command: "uvx" }, { name: "Fetcher" }),
    ]);
    const user = userEvent.setup();
    renderPanel();

    await user.type(searchBox(), "web");

    expect(screen.getByText("Fetcher")).toBeInTheDocument();
    expect(screen.queryByText("GitHub")).not.toBeInTheDocument();
  });

  it("shows a no-results message instead of the onboarding empty state", async () => {
    const user = userEvent.setup();
    renderPanel();

    await user.type(searchBox(), "nothing-matches");

    expect(screen.getByText("mcp.noSearchResults")).toBeInTheDocument();
    expect(
      screen.queryByText("mcp.unifiedPanel.noServers"),
    ).not.toBeInTheDocument();
    expectVisibleNames([]);
  });

  it("restores the full list with the clear button and with Escape", async () => {
    const user = userEvent.setup();
    renderPanel();

    await user.type(searchBox(), "sqlite");
    expectVisibleNames(["SQLite"]);

    await user.click(screen.getByRole("button", { name: "common.clear" }));
    expect(searchBox()).toHaveValue("");
    expectVisibleNames(ALL_NAMES);

    await user.type(searchBox(), "nothing-matches");
    expect(screen.getByText("mcp.noSearchResults")).toBeInTheDocument();
    // Escape that only cancels an IME composition keeps the query.
    fireEvent.keyDown(searchBox(), { key: "Escape", isComposing: true });
    expect(searchBox()).toHaveValue("nothing-matches");
    await user.keyboard("{Escape}");
    expect(searchBox()).toHaveValue("");
    expectVisibleNames(ALL_NAMES);
  });

  it("does not render the search box with five or fewer servers", () => {
    serversState = toMap(SERVERS.slice(0, 5));
    renderPanel();

    expect(
      screen.queryByRole("textbox", { name: "mcp.searchPlaceholder" }),
    ).not.toBeInTheDocument();
    expectVisibleNames(GIT_NAMES);
  });
});
