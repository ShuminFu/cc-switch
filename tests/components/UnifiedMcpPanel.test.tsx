import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createRef } from "react";
import UnifiedMcpPanel, {
  type UnifiedMcpPanelHandle,
} from "@/components/mcp/UnifiedMcpPanel";

const m = vi.hoisted(() => ({
  servers: {} as Record<string, unknown> | undefined,
  toggle: vi.fn(),
  remove: vi.fn(),
  importApps: vi.fn(),
  upsert: vi.fn(),
  conflicts: vi.fn(),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({ data: m.servers, isLoading: false }),
  useToggleMcpApp: () => ({ mutateAsync: m.toggle }),
  useDeleteMcpServer: () => ({ mutateAsync: m.remove }),
  useImportMcpFromApps: () => ({ mutateAsync: m.importApps }),
  useUpsertMcpServer: () => ({ mutateAsync: m.upsert }),
}));
vi.mock("@/lib/api/mcp", () => ({
  mcpApi: { importConflicts: m.conflicts },
}));
vi.mock("sonner", () => ({
  toast: { success: m.toastSuccess, error: m.toastError },
}));
vi.mock("@/components/common/AppToggleGroup", () => ({
  AppToggleGroup: ({
    onToggle,
  }: {
    onToggle: (app: string, enabled: boolean) => void;
  }) => <button onClick={() => onToggle("codex", true)}>toggle-codex</button>,
}));
vi.mock("@/components/common/AppCountBar", () => ({
  AppCountBar: ({ counts }: { counts: Record<string, number> }) => (
    <div data-testid="counts">{JSON.stringify(counts)}</div>
  ),
}));
vi.mock("@/components/mcp/McpFormModal", () => ({
  default: ({
    editingId,
    initialData,
  }: {
    editingId?: string;
    initialData?: { id: string; server: { command?: string } };
  }) => (
    <div data-testid="form">
      editing:{editingId ?? "new"}
      {initialData && !editingId
        ? ` prefill:${initialData.id}:${initialData.server.command}`
        : ""}
    </div>
  ),
}));
vi.mock("@/components/mcp/McpRegistryDialog", () => ({
  McpRegistryDialog: ({
    onInstall,
  }: {
    onInstall: (entry: unknown, option: unknown) => void;
  }) => (
    <button
      onClick={() =>
        onInstall(
          { name: "io.example/fetch", suggestedId: "fetch", options: [] },
          {
            source: "npm",
            transport: "stdio",
            label: "fetch",
            spec: { type: "stdio", command: "npx" },
            env: [],
            headers: [],
          },
        )
      }
    >
      registry-install
    </button>
  ),
}));
vi.mock("@/components/mcp/McpImportConflictsDialog", () => ({
  McpImportConflictsDialog: ({ conflicts }: { conflicts: unknown[] }) => (
    <div data-testid="conflicts">{conflicts.length}</div>
  ),
}));
vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    onConfirm,
    onCancel,
  }: {
    isOpen: boolean;
    onConfirm: () => void;
    onCancel: () => void;
  }) =>
    isOpen ? (
      <div data-testid="confirm">
        <button onClick={onConfirm}>confirm</button>
        <button onClick={onCancel}>cancel</button>
      </div>
    ) : null,
}));

const fetchServer = {
  id: "fetch",
  name: "Fetch",
  server: { type: "stdio", command: "uvx" },
  apps: { claude: true, codex: false },
};

describe("UnifiedMcpPanel (UX-26)", () => {
  beforeEach(() => {
    m.servers = { fetch: fetchServer };
    for (const fn of Object.values(m)) {
      if (typeof fn === "function")
        (fn as ReturnType<typeof vi.fn>).mockReset();
    }
    m.conflicts.mockResolvedValue([]);
  });

  it("counts enabled apps across servers", () => {
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    const counts = JSON.parse(screen.getByTestId("counts").textContent ?? "{}");
    expect(counts.claude).toBe(1);
    expect(counts.codex).toBe(0);
  });

  it("deletes after confirmation and offers an undo that restores the definition", async () => {
    m.remove.mockResolvedValue(undefined);
    m.upsert.mockResolvedValue(undefined);
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);

    fireEvent.click(screen.getByTitle("common.delete"));
    expect(m.remove).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() => expect(m.remove).toHaveBeenCalledWith("fetch"));

    const [, opts] = m.toastSuccess.mock.calls[0];
    expect(opts.action.label).toBe("common.undo");
    opts.action.onClick();
    expect(m.upsert).toHaveBeenCalledWith(fetchServer);
  });

  it("shows an error toast and keeps the dialog when the delete fails", async () => {
    m.remove.mockRejectedValue(new Error("locked"));
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    fireEvent.click(screen.getByTitle("common.delete"));
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() => expect(m.toastError).toHaveBeenCalled());
    expect(screen.getByTestId("confirm")).toBeInTheDocument();
  });

  it("reports a failed app toggle", async () => {
    m.toggle.mockRejectedValue(new Error("write failed"));
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    fireEvent.click(screen.getByText("toggle-codex"));
    await waitFor(() =>
      expect(m.toggle).toHaveBeenCalledWith({
        serverId: "fetch",
        app: "codex",
        enabled: true,
      }),
    );
    await waitFor(() => expect(m.toastError).toHaveBeenCalled());
  });

  it("imports through the handle and lists conflicting definitions", async () => {
    m.importApps.mockResolvedValue(2);
    m.conflicts.mockResolvedValue([{ id: "fetch" }]);
    const ref = createRef<UnifiedMcpPanelHandle>();
    render(<UnifiedMcpPanel ref={ref} onOpenChange={vi.fn()} />);

    await act(async () => {
      await ref.current?.openImport();
    });
    expect(m.toastSuccess).toHaveBeenCalledWith(
      "mcp.unifiedPanel.importSuccess",
      expect.anything(),
    );
    expect(screen.getByTestId("conflicts")).toHaveTextContent("1");
  });

  it("opens the form for edit and add", () => {
    const ref = createRef<UnifiedMcpPanelHandle>();
    render(<UnifiedMcpPanel ref={ref} onOpenChange={vi.fn()} />);
    fireEvent.click(screen.getByTitle("common.edit"));
    expect(screen.getByTestId("form")).toHaveTextContent("editing:fetch");
    act(() => ref.current?.openAdd());
    expect(screen.getByTestId("form")).toHaveTextContent("editing:new");
  });

  it("prefills the add form from a registry entry with a unique id (MCP-F3)", () => {
    const ref = createRef<UnifiedMcpPanelHandle>();
    render(<UnifiedMcpPanel ref={ref} onOpenChange={vi.fn()} />);
    act(() => ref.current?.openRegistry());
    fireEvent.click(screen.getByText("registry-install"));
    expect(screen.getByTestId("form")).toHaveTextContent(
      "editing:new prefill:fetch-1:npx",
    );
  });

  it("shows the empty state without servers", () => {
    m.servers = {};
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    expect(screen.getByText("mcp.unifiedPanel.noServers")).toBeInTheDocument();
  });
});

describe("UnifiedMcpPanel bulk operations (UX-F4)", () => {
  const gitServer = {
    id: "git",
    name: "Git",
    server: { type: "stdio", command: "uvx" },
    apps: { claude: true, codex: true },
  };

  beforeEach(() => {
    m.servers = { fetch: fetchServer, git: gitServer };
    for (const fn of Object.values(m)) {
      if (typeof fn === "function")
        (fn as ReturnType<typeof vi.fn>).mockReset();
    }
    m.conflicts.mockResolvedValue([]);
  });

  const enterSelection = () => {
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /bulkList.select/ }));
  };

  it("shows checkboxes only in selection mode and selects all", () => {
    render(<UnifiedMcpPanel onOpenChange={vi.fn()} />);
    expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: /bulkList.select/ }));
    expect(screen.getAllByRole("checkbox")).toHaveLength(2);
    fireEvent.click(screen.getByText("bulkList.selectAll"));
    for (const box of screen.getAllByRole("checkbox")) {
      expect(box).toHaveAttribute("data-state", "checked");
    }
    fireEvent.click(screen.getByLabelText("bulkList.exit"));
    expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
  });

  it("disables the selection in one app, skipping servers already off", async () => {
    m.toggle.mockResolvedValue(undefined);
    enterSelection();
    fireEvent.click(screen.getByText("bulkList.selectAll"));
    fireEvent.change(screen.getByLabelText("bulkList.appLabel"), {
      target: { value: "codex" },
    });
    fireEvent.click(screen.getByText("bulkList.disable"));
    await waitFor(() => expect(m.toastSuccess).toHaveBeenCalled());
    expect(m.toggle).toHaveBeenCalledTimes(1);
    expect(m.toggle).toHaveBeenCalledWith({
      serverId: "git",
      app: "codex",
      enabled: false,
    });
  });

  it("deletes the selection after confirming and undoes all of it", async () => {
    m.remove.mockResolvedValue(true);
    m.upsert.mockResolvedValue(undefined);
    enterSelection();
    for (const box of screen.getAllByRole("checkbox")) fireEvent.click(box);
    expect(screen.getByText("bulkList.clearSelection")).toBeInTheDocument();
    fireEvent.click(screen.getByText("bulkList.mcp.delete"));
    expect(m.remove).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() => expect(m.remove).toHaveBeenCalledTimes(2));

    const [, opts] = m.toastSuccess.mock.calls[0];
    opts.action.onClick();
    await waitFor(() => expect(m.upsert).toHaveBeenCalledTimes(2));
    expect(m.upsert).toHaveBeenCalledWith(fetchServer);
    expect(m.upsert).toHaveBeenCalledWith(gitServer);
  });
});
