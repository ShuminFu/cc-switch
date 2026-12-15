import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { toast } from "sonner";
import { beforeEach, describe, expect, it, vi } from "vitest";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import type { McpServer } from "@/types";

const deleteServerMock = vi.fn();

const SERVER: McpServer = {
  id: "fetch",
  name: "Fetch",
  server: { type: "stdio", command: "uvx", args: ["mcp-server-fetch"] },
  apps: {
    claude: true,
    codex: false,
    gemini: false,
    opencode: false,
    openclaw: false,
    hermes: false,
  },
};

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({
    data: { [SERVER.id]: SERVER },
    isLoading: false,
  }),
  useToggleMcpApp: () => ({ mutateAsync: vi.fn() }),
  useDeleteMcpServer: () => ({ mutateAsync: deleteServerMock }),
  useImportMcpFromApps: () => ({ mutateAsync: vi.fn() }),
}));

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

const DELETE_TITLE = "mcp.unifiedPanel.deleteServer";

const openDeleteConfirm = () => {
  render(<UnifiedMcpPanel onOpenChange={() => {}} />);
  fireEvent.click(screen.getByTitle("common.delete"));
  const dialog = screen.getByRole("dialog", { name: DELETE_TITLE });
  return {
    dialog,
    confirm: within(dialog).getByRole("button", { name: "common.confirm" }),
  };
};

describe("UnifiedMcpPanel delete confirm (CCS-278)", () => {
  beforeEach(() => {
    deleteServerMock.mockReset();
  });

  it("deletes once on a double click and closes on success", async () => {
    const request = deferred();
    deleteServerMock.mockReturnValue(request.promise);
    const { confirm } = openDeleteConfirm();

    fireEvent.click(confirm);
    fireEvent.click(confirm);

    expect(deleteServerMock).toHaveBeenCalledTimes(1);
    expect(deleteServerMock).toHaveBeenCalledWith("fetch");
    expect(confirm).toBeDisabled();

    await act(async () => {
      request.resolve();
    });
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: DELETE_TITLE }),
      ).not.toBeInTheDocument(),
    );
    expect(toast.success).toHaveBeenCalledTimes(1);
  });

  it("cannot be cancelled while the delete runs, so it cannot be confirmed twice", async () => {
    const request = deferred();
    deleteServerMock.mockReturnValue(request.promise);
    const { dialog, confirm } = openDeleteConfirm();

    fireEvent.click(confirm);
    const cancel = within(dialog).getByRole("button", {
      name: "common.cancel",
    });
    expect(cancel).toBeDisabled();
    fireEvent.click(cancel);
    fireEvent.keyDown(dialog, { key: "Escape" });

    // Still the same dialog (not remounted), so the guard still holds.
    expect(screen.getByRole("dialog", { name: DELETE_TITLE })).toBe(dialog);
    fireEvent.click(confirm);
    expect(deleteServerMock).toHaveBeenCalledTimes(1);

    await act(async () => {
      request.resolve();
    });
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: DELETE_TITLE }),
      ).not.toBeInTheDocument(),
    );
    expect(deleteServerMock).toHaveBeenCalledTimes(1);
  });

  it("keeps the dialog open with the button enabled after a failure", async () => {
    deleteServerMock.mockRejectedValue(new Error("server busy"));
    const { dialog, confirm } = openDeleteConfirm();

    fireEvent.click(confirm);

    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("common.error", {
        description: "Error: server busy",
      }),
    );
    expect(dialog).toBeInTheDocument();
    expect(confirm).toBeEnabled();
  });
});
