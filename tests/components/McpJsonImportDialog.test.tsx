import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { McpJsonImportDialog } from "@/components/mcp/McpJsonImportDialog";
import { server } from "../msw/server";
import { getSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

const toastSuccessMock = vi.hoisted(() => vi.fn());
const toastErrorMock = vi.hoisted(() => vi.fn());

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

const IMPORT_URL = "http://tauri.local/import_mcp_servers_from_json";

const BLOCK = JSON.stringify({
  mcpServers: {
    fetch: { command: "uvx", args: ["mcp-server-fetch"] },
    github: { type: "http", url: "https://mcp.example.com/github" },
  },
});

const renderDialog = (
  props: Partial<React.ComponentProps<typeof McpJsonImportDialog>> = {},
) => {
  const onOpenChange = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <McpJsonImportDialog
        open
        onOpenChange={onOpenChange}
        existingIds={["github"]}
        {...props}
      />
    </QueryClientProvider>,
  );
  return { onOpenChange };
};

const paste = (text: string) =>
  fireEvent.change(
    screen.getByRole("textbox", { name: "mcp.pasteJsonTitle" }),
    { target: { value: text } },
  );

const importButton = () => screen.getByRole("button", { name: "mcp.import" });

describe("McpJsonImportDialog", () => {
  it("previews detected ids and marks them new or existing", async () => {
    renderDialog();
    expect(importButton()).toBeDisabled();

    paste(BLOCK);

    const fetchRow = screen.getByText("fetch").closest("li");
    const githubRow = screen.getByText("github").closest("li");
    expect(fetchRow).toHaveTextContent("mcp.pasteJsonNew");
    expect(githubRow).toHaveTextContent("mcp.pasteJsonExists");
    expect(importButton()).toBeEnabled();
  });

  it("shows an error and keeps Import disabled for non-server JSON", () => {
    renderDialog();

    paste('{ "command": "npx" }');

    expect(screen.getByText("mcp.pasteJsonInvalid")).toBeInTheDocument();
    expect(importButton()).toBeDisabled();
  });

  it("disables Import when no app is selected", () => {
    renderDialog();
    paste(BLOCK);

    const claude = screen.getByRole("checkbox", {
      name: "mcp.unifiedPanel.apps.claude",
    });
    expect(claude).toBeChecked();
    fireEvent.click(claude);

    expect(claude).not.toBeChecked();
    expect(importButton()).toBeDisabled();
  });

  it("only offers apps that are visible", async () => {
    server.use(
      http.post("http://tauri.local/get_settings", () =>
        HttpResponse.json({
          ...getSettings(),
          visibleApps: {
            claude: true,
            "claude-desktop": true,
            codex: true,
            gemini: false,
            grokbuild: false,
            opencode: true,
            openclaw: true,
            hermes: false,
          },
        }),
      ),
    );
    renderDialog();

    await waitFor(() =>
      expect(
        screen.queryByRole("checkbox", {
          name: "mcp.unifiedPanel.apps.gemini",
        }),
      ).not.toBeInTheDocument(),
    );
    expect(
      screen.getByRole("checkbox", { name: "mcp.unifiedPanel.apps.codex" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", {
        name: "mcp.unifiedPanel.apps.openclaw",
      }),
    ).not.toBeInTheDocument();
  });

  it("sends the pasted content and selected apps, then closes on full success", async () => {
    let payload: unknown;
    server.use(
      http.post(IMPORT_URL, async ({ request }) => {
        payload = await request.json();
        return HttpResponse.json({
          importedCount: 2,
          importedIds: ["fetch", "github"],
          failed: [],
        });
      }),
    );
    const { onOpenChange } = renderDialog();

    paste(BLOCK);
    fireEvent.click(
      screen.getByRole("checkbox", { name: "mcp.unifiedPanel.apps.codex" }),
    );
    fireEvent.click(importButton());

    await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false));
    expect(payload).toEqual({ content: BLOCK, apps: ["claude", "codex"] });
    expect(toastSuccessMock).toHaveBeenCalledWith(
      'mcp.pasteJsonResult:{"count":2,"failed":0}',
      expect.anything(),
    );
  });

  it("lists failures and stays open when some servers fail", async () => {
    server.use(
      http.post(IMPORT_URL, () =>
        HttpResponse.json({
          importedCount: 1,
          importedIds: ["fetch"],
          failed: [
            { id: "github", error: "http 类型的 MCP 服务器缺少 url 字段" },
          ],
        }),
      ),
    );
    const { onOpenChange } = renderDialog({ existingIds: [] });

    paste(BLOCK);
    fireEvent.click(importButton());

    const summary = await screen.findByRole("status");
    expect(summary).toHaveTextContent(
      'mcp.pasteJsonResult:{"count":1,"failed":1}',
    );
    expect(summary).toHaveTextContent(
      "github: http 类型的 MCP 服务器缺少 url 字段",
    );
    expect(onOpenChange).not.toHaveBeenCalled();
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("shows the backend error when the whole import is rejected", async () => {
    server.use(
      http.post(IMPORT_URL, () =>
        HttpResponse.json("Too many MCP servers (101, max 100)", {
          status: 500,
        }),
      ),
    );
    renderDialog();

    paste(BLOCK);
    fireEvent.click(importButton());

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalled());
    expect(toastErrorMock.mock.calls[0][1]).toEqual({
      description: expect.stringContaining("Too many MCP servers"),
    });
  });
});
