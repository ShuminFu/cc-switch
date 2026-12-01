import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { McpRegistryDialog } from "@/components/mcp/McpRegistryDialog";
import type { McpRegistryPage } from "@/lib/api/bindings/mcp";

const m = vi.hoisted(() => ({ search: vi.fn() }));

vi.mock("@/lib/api/mcp", () => ({
  mcpApi: { searchRegistry: m.search },
}));
vi.mock("@/lib/api", () => ({
  settingsApi: { openExternal: vi.fn().mockResolvedValue(undefined) },
}));

const page: McpRegistryPage = {
  entries: [
    {
      name: "io.example/files",
      suggestedId: "files",
      title: "Files",
      description: "File access",
      version: "1.2.0",
      options: [
        {
          source: "npm",
          transport: "stdio",
          label: "@example/files@1.2.0",
          spec: {
            type: "stdio",
            command: "npx",
            args: ["-y", "@example/files@1.2.0"],
          },
          env: [{ name: "FILES_TOKEN", required: true, secret: true }],
          headers: [],
        },
        {
          source: "mcpb",
          transport: "stdio",
          label: "files.mcpb",
          spec: null,
          env: [],
          headers: [],
        },
      ],
    },
  ],
  nextCursor: "next-1",
};

describe("McpRegistryDialog (MCP-F3)", () => {
  beforeEach(() => {
    m.search.mockReset();
  });

  it("lists entries with required variables and installs an option", async () => {
    m.search.mockResolvedValue(page);
    const onInstall = vi.fn();
    render(<McpRegistryDialog onInstall={onInstall} onClose={vi.fn()} />);

    await screen.findByText("Files");
    expect(m.search).toHaveBeenCalledWith("", undefined);
    expect(screen.getByText("FILES_TOKEN")).toBeInTheDocument();
    expect(screen.getByText("mcp.registry.manualOnly")).toBeInTheDocument();

    fireEvent.click(screen.getByText("mcp.registry.install"));
    expect(onInstall).toHaveBeenCalledWith(
      page.entries[0],
      page.entries[0].options[0],
    );
  });

  it("searches and loads the next page", async () => {
    m.search.mockResolvedValue(page);
    render(<McpRegistryDialog onInstall={vi.fn()} onClose={vi.fn()} />);
    await screen.findByText("Files");

    fireEvent.change(
      screen.getByPlaceholderText("mcp.registry.searchPlaceholder"),
      { target: { value: "files" } },
    );
    fireEvent.click(screen.getByText("mcp.registry.search"));
    await waitFor(() =>
      expect(m.search).toHaveBeenLastCalledWith("files", undefined),
    );

    m.search.mockResolvedValue({ ...page, nextCursor: null });
    fireEvent.click(await screen.findByText("mcp.registry.loadMore"));
    await waitFor(() =>
      expect(m.search).toHaveBeenLastCalledWith("files", "next-1"),
    );
    await waitFor(() =>
      expect(screen.getAllByTestId("mcp-registry-entry")).toHaveLength(2),
    );
  });

  it("shows a readable message when the registry is offline", async () => {
    m.search.mockImplementation(async () => {
      throw new Error("MCP registry unavailable: error sending request");
    });
    render(<McpRegistryDialog onInstall={vi.fn()} onClose={vi.fn()} />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "mcp.registry.unavailable",
    );
    expect(screen.getByText("mcp.registry.useBuiltIn")).toBeInTheDocument();
  });
});
