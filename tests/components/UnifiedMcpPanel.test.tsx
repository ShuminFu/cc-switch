import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { createRef } from "react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import UnifiedMcpPanel, {
  type UnifiedMcpPanelHandle,
} from "@/components/mcp/UnifiedMcpPanel";
import type { McpServer } from "@/types";
import { flushPendingDeletes } from "@/lib/undoableDelete";

const mcp = vi.hoisted(() => ({
  servers: undefined as Record<string, McpServer> | undefined,
  isLoading: false,
  toggle: vi.fn(),
  remove: vi.fn(),
  importFromApps: vi.fn(),
}));
vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({ data: mcp.servers, isLoading: mcp.isLoading }),
  useToggleMcpApp: () => ({ mutateAsync: mcp.toggle }),
  useDeleteMcpServer: () => ({ mutateAsync: mcp.remove }),
  useImportMcpFromApps: () => ({ mutateAsync: mcp.importFromApps }),
}));

const openExternalMock = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api")>()),
  settingsApi: { openExternal: openExternalMock },
}));

vi.mock("@/components/mcp/McpFormModal", () => ({
  default: ({
    editingId,
    existingIds,
    onClose,
  }: {
    editingId?: string;
    existingIds: string[];
    onClose: () => void;
  }) => (
    <div data-testid="mcp-form">
      <span>editing:{editingId ?? "new"}</span>
      <span>existing:{existingIds.join(",")}</span>
      <button onClick={onClose}>close-form</button>
    </div>
  ),
}));

const toastMock = vi.hoisted(() =>
  Object.assign(vi.fn(), {
    success: vi.fn(),
    error: vi.fn(),
    dismiss: vi.fn(),
  }),
);
vi.mock("sonner", () => ({ toast: toastMock }));

const server = (
  id: string,
  apps: Partial<Record<string, boolean>>,
  extra: Partial<McpServer> = {},
): McpServer =>
  ({
    id,
    name: id,
    server: { type: "stdio", command: "npx" },
    apps,
    ...extra,
  }) as McpServer;

function renderPanel() {
  const ref = createRef<UnifiedMcpPanelHandle>();
  render(<UnifiedMcpPanel ref={ref} onOpenChange={vi.fn()} />);
  return ref;
}

/** App toggle buttons of a row, in MCP_APP_IDS order (claude, codex, ...). */
const appToggles = (row: number) =>
  Array.from(
    document.querySelectorAll<HTMLButtonElement>("button.w-7.h-7.rounded-lg"),
  ).slice(row * 6, row * 6 + 6);

beforeEach(() => {
  mcp.servers = {};
  mcp.isLoading = false;
  mcp.toggle = vi.fn().mockResolvedValue(undefined);
  mcp.remove = vi.fn().mockResolvedValue(undefined);
  mcp.importFromApps = vi.fn().mockResolvedValue(0);
  toastMock.success.mockReset();
  toastMock.error.mockReset();
  openExternalMock.mockReset();
});

describe("UnifiedMcpPanel", () => {
  it("shows loading and empty states", () => {
    mcp.isLoading = true;
    const { unmount } = render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    expect(screen.getByText("mcp.loading")).toBeInTheDocument();
    unmount();

    mcp.isLoading = false;
    renderPanel();
    expect(screen.getByText("mcp.unifiedPanel.noServers")).toBeInTheDocument();
  });

  it("lists servers with description or tags", () => {
    mcp.servers = {
      fetch: server("fetch", { claude: true }, { description: "HTTP fetch" }),
      git: server("git", {}, { tags: ["vcs", "local"] }),
    };
    renderPanel();
    expect(screen.getByText("fetch")).toBeInTheDocument();
    expect(screen.getByText("HTTP fetch")).toBeInTheDocument();
    expect(screen.getByText("vcs, local")).toBeInTheDocument();
  });

  it("toggles a server for an app", async () => {
    mcp.servers = { fetch: server("fetch", { claude: true }) };
    renderPanel();

    const [claude, codex] = appToggles(0);
    fireEvent.click(claude);
    fireEvent.click(codex);

    await waitFor(() => expect(mcp.toggle).toHaveBeenCalledTimes(2));
    expect(mcp.toggle).toHaveBeenNthCalledWith(1, {
      serverId: "fetch",
      app: "claude",
      enabled: false,
    });
    expect(mcp.toggle).toHaveBeenNthCalledWith(2, {
      serverId: "fetch",
      app: "codex",
      enabled: true,
    });
  });

  it("reports a failed toggle", async () => {
    mcp.servers = { fetch: server("fetch", {}) };
    mcp.toggle = vi.fn().mockRejectedValue("denied");
    renderPanel();
    fireEvent.click(appToggles(0)[0]);
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("common.error", {
        description: "denied",
      }),
    );
  });

  it("opens the form to add or edit through the handle and buttons", () => {
    mcp.servers = { fetch: server("fetch", {}), git: server("git", {}) };
    const ref = renderPanel();

    act(() => ref.current?.openAdd());
    expect(screen.getByText("editing:new")).toBeInTheDocument();
    expect(screen.getByText("existing:fetch,git")).toBeInTheDocument();
    fireEvent.click(screen.getByText("close-form"));

    fireEvent.click(screen.getAllByTitle("common.edit")[1]);
    expect(screen.getByText("editing:git")).toBeInTheDocument();
  });

  it("deletes a server after confirmation", async () => {
    mcp.servers = { fetch: server("fetch", {}) };
    renderPanel();

    fireEvent.click(screen.getByTitle("common.delete"));
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));

    // UX-05: hidden at once, committed after the undo window
    await waitFor(() => expect(screen.queryByText("fetch")).toBeNull());
    expect(mcp.remove).not.toHaveBeenCalled();
    await act(async () => {
      await flushPendingDeletes();
    });
    expect(mcp.remove).toHaveBeenCalledWith("fetch");
  });

  it("Undo in the delete toast restores the server and never deletes it (UX-05)", async () => {
    mcp.servers = { fetch: server("fetch", {}) };
    renderPanel();

    fireEvent.click(screen.getByTitle("common.delete"));
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    await waitFor(() => expect(screen.queryByText("fetch")).toBeNull());

    const options = toastMock.mock.calls.at(-1)?.[1] as {
      action: { onClick: () => void };
    };
    act(() => options.action.onClick());
    expect(await screen.findByText("fetch")).toBeInTheDocument();
    await act(async () => {
      await flushPendingDeletes();
    });
    expect(mcp.remove).not.toHaveBeenCalled();
  });

  it("imports servers from the apps through the handle", async () => {
    const ref = renderPanel();

    await act(async () => {
      await ref.current?.openImport();
    });
    expect(toastMock.success).toHaveBeenLastCalledWith(
      "mcp.unifiedPanel.noImportFound",
      { closeButton: true },
    );

    mcp.importFromApps.mockResolvedValueOnce(3);
    await act(async () => {
      await ref.current?.openImport();
    });
    expect(toastMock.success).toHaveBeenLastCalledWith(
      "mcp.unifiedPanel.importSuccess",
      { closeButton: true },
    );
  });

  it("opens the server docs", () => {
    mcp.servers = {
      custom: server("custom", {}, { docs: "https://docs.example.com" }),
    };
    openExternalMock.mockResolvedValue(undefined);
    renderPanel();
    fireEvent.click(screen.getByTitle("mcp.presets.docs"));
    expect(openExternalMock).toHaveBeenCalledWith("https://docs.example.com");
  });

  it("searches name, description and command (UX-07)", () => {
    mcp.servers = {
      fetch: server("fetch", {}, { description: "Fetch web pages" }),
      git: server("git", {}, {
        server: { type: "stdio", command: "uvx", args: ["mcp-server-git"] },
      } as Partial<McpServer>),
    };
    renderPanel();
    const search = screen.getByRole("searchbox", { name: "list.searchMcp" });
    fireEvent.change(search, { target: { value: "web pages" } });
    expect(screen.getByText("fetch")).toBeInTheDocument();
    expect(screen.queryByText("git")).not.toBeInTheDocument();
    fireEvent.change(search, { target: { value: "mcp-server-git" } });
    expect(screen.getByText("git")).toBeInTheDocument();
    expect(screen.queryByText("fetch")).not.toBeInTheDocument();
    fireEvent.change(search, { target: { value: "nothing-like-this" } });
    expect(screen.getByText("list.noMatches")).toBeInTheDocument();
  });

  it("bulk-enables the selected servers for one app (UX-07)", async () => {
    mcp.servers = {
      a: server("a", { claude: false }),
      b: server("b", { claude: true }),
      c: server("c", { claude: false }),
    };
    mcp.toggle.mockResolvedValue(undefined);
    renderPanel();
    // select all, then deselect c
    fireEvent.click(screen.getByRole("checkbox", { name: "list.selectAll" }));
    const items = screen.getAllByRole("checkbox", { name: "list.selectItem" });
    fireEvent.click(items[2]);
    expect(screen.getByText("list.selectedCount")).toBeInTheDocument();

    const trigger = screen.getByRole("button", { name: /list\.enableIn/ });
    await userEvent.setup().click(trigger);
    const items2 = await screen.findAllByRole("menuitem");
    fireEvent.click(items2[0]);

    await waitFor(() => expect(mcp.toggle).toHaveBeenCalledTimes(1));
    // b is already enabled; c is not selected
    expect(mcp.toggle).toHaveBeenCalledWith({
      serverId: "a",
      app: "claude",
      enabled: true,
    });
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "list.bulkDone",
        expect.anything(),
      ),
    );
  });
});
