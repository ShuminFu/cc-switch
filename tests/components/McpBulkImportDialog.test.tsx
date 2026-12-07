import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import McpBulkImportDialog from "@/components/mcp/McpBulkImportDialog";
import { createTestQueryClient } from "../utils/testQueryClient";

const importServersJsonMock = vi.hoisted(() => vi.fn());
const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  warning: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@/lib/api/mcp", () => ({
  mcpApi: {
    importServersJson: (...args: unknown[]) => importServersJsonMock(...args),
  },
}));

vi.mock("sonner", () => ({ toast: toastMock }));

const THREE_SERVERS = JSON.stringify({
  mcpServers: {
    fetch: { command: "uvx", args: ["mcp-server-fetch"] },
    time: { command: "uvx", args: ["mcp-server-time"] },
    remote: { type: "http", url: "https://mcp.example.com" },
  },
});

const DEFAULT_APPS = {
  claude: true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: false,
  hermes: false,
};

const renderDialog = (existingIds: string[] = []) => {
  const onClose = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <McpBulkImportDialog isOpen onClose={onClose} existingIds={existingIds} />
    </QueryClientProvider>,
  );
  return { onClose };
};

const paste = (text: string) =>
  fireEvent.change(screen.getByLabelText("mcp.bulkImport.inputLabel"), {
    target: { value: text },
  });

const rowCheckbox = (id: string) => screen.getByRole("checkbox", { name: id });

const importButton = () =>
  screen.getByRole("button", { name: /mcp\.bulkImport\.import/ });

describe("McpBulkImportDialog", () => {
  beforeEach(() => {
    importServersJsonMock.mockReset();
  });

  it("previews every server and labels existing ids", () => {
    renderDialog(["fetch"]);
    paste(THREE_SERVERS);

    expect(screen.getAllByTestId("mcp-bulk-import-row")).toHaveLength(3);
    expect(screen.getByText("mcp.bulkImport.existing")).toBeInTheDocument();

    // Existing ids are opt-in; valid new ids are checked by default
    expect(rowCheckbox("fetch")).toHaveAttribute("aria-checked", "false");
    expect(rowCheckbox("time")).toHaveAttribute("aria-checked", "true");
    expect(rowCheckbox("remote")).toHaveAttribute("aria-checked", "true");
  });

  it("sends only the checked rows in one backend call", async () => {
    importServersJsonMock.mockResolvedValue({
      importedCount: 2,
      importedIds: ["fetch", "remote"],
      failed: [],
    });
    const { onClose } = renderDialog(["fetch"]);
    paste(THREE_SERVERS);

    fireEvent.click(rowCheckbox("fetch")); // opt in the existing id
    fireEvent.click(rowCheckbox("time")); // opt out a new one
    fireEvent.click(importButton());

    await waitFor(() => expect(importServersJsonMock).toHaveBeenCalledTimes(1));
    expect(importServersJsonMock).toHaveBeenCalledWith(
      {
        fetch: { command: "uvx", args: ["mcp-server-fetch"] },
        remote: { type: "http", url: "https://mcp.example.com" },
      },
      DEFAULT_APPS,
    );
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(toastMock.success).toHaveBeenCalledWith(
      "mcp.unifiedPanel.importSuccess",
      expect.anything(),
    );
    expect(toastMock.warning).not.toHaveBeenCalled();
  });

  it("handles ids that collide with Object prototype names", () => {
    renderDialog(["constructor"]);
    paste(
      JSON.stringify({
        mcpServers: {
          constructor: { command: "uvx" },
          toString: { command: "uvx" },
        },
      }),
    );

    expect(rowCheckbox("constructor")).toHaveAttribute("aria-checked", "false");
    expect(rowCheckbox("toString")).toHaveAttribute("aria-checked", "true");
  });

  it("disables rows with an issue and shows the reason", () => {
    renderDialog();
    paste(
      JSON.stringify({
        mcpServers: {
          ok: { command: "uvx" },
          " padded": { command: "uvx" },
          broken: { type: "stdio" },
        },
      }),
    );

    expect(rowCheckbox("ok")).not.toBeDisabled();
    // the accessible name is whitespace-normalised; the id itself is not trimmed
    expect(rowCheckbox("padded")).toBeDisabled();
    expect(rowCheckbox("broken")).toBeDisabled();
    expect(
      screen.getByText("mcp.bulkImport.issue.invalidId"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("mcp.bulkImport.issue.commandRequired"),
    ).toBeInTheDocument();
  });

  it("shows one summary toast listing the failed ids", async () => {
    importServersJsonMock.mockResolvedValue({
      importedCount: 1,
      importedIds: ["time"],
      failed: [
        { id: "remote", error: "http 类型的 MCP 服务器缺少 url 字段" },
        { id: "fetch", error: "disk full" },
      ],
    });
    const { onClose } = renderDialog();
    paste(THREE_SERVERS);
    fireEvent.click(importButton());

    await waitFor(() => expect(toastMock.warning).toHaveBeenCalledTimes(1));
    const [message, options] = toastMock.warning.mock.calls[0];
    expect(message).toBe("mcp.bulkImport.summary");
    expect(options.description).toContain("remote: mcp.wizard.urlRequired");
    expect(options.description).toContain("fetch: disk full");
    expect(toastMock.success).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("keeps the dialog open when every entry failed", async () => {
    importServersJsonMock.mockResolvedValue({
      importedCount: 0,
      importedIds: [],
      failed: [{ id: "fetch", error: "boom" }],
    });
    const { onClose } = renderDialog();
    paste('"fetch": {"command": "uvx"}');
    fireEvent.click(importButton());

    await waitFor(() => expect(toastMock.warning).toHaveBeenCalledTimes(1));
    expect(onClose).not.toHaveBeenCalled();
  });

  it("shows invalid JSON inline and never calls the backend", () => {
    renderDialog();
    paste("{ not json");

    expect(screen.getByRole("alert")).toHaveTextContent(
      "mcp.bulkImport.error.invalidJson",
    );
    expect(importButton()).toBeDisabled();
    fireEvent.click(importButton());
    expect(importServersJsonMock).not.toHaveBeenCalled();
  });

  it("imports as store-only when every app is unchecked", async () => {
    importServersJsonMock.mockResolvedValue({
      importedCount: 1,
      importedIds: ["fetch"],
      failed: [],
    });
    renderDialog(["fetch"]);
    paste('{"servers": {"fetch": {"command": "uvx"}}, "inputs": []}');

    for (const app of ["claude", "codex", "gemini", "grokbuild"]) {
      fireEvent.click(
        screen.getByRole("checkbox", { name: `mcp.unifiedPanel.apps.${app}` }),
      );
    }
    expect(
      screen.getByText("mcp.bulkImport.existingUnchanged"),
    ).toBeInTheDocument();
    expect(screen.getByText("mcp.bulkImport.noAppsHint")).toBeInTheDocument();

    fireEvent.click(rowCheckbox("fetch"));
    fireEvent.click(importButton());

    await waitFor(() => expect(importServersJsonMock).toHaveBeenCalledTimes(1));
    expect(importServersJsonMock).toHaveBeenCalledWith(
      { fetch: { command: "uvx" } },
      {
        claude: false,
        codex: false,
        gemini: false,
        grokbuild: false,
        opencode: false,
        hermes: false,
      },
    );
  });
});
