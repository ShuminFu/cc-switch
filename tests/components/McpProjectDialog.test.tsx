import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { McpProjectDialog } from "@/components/mcp/McpProjectDialog";
import type { ProjectMcpState } from "@/lib/api/mcpRegistry";
import type { McpServer } from "@/types";
import { server } from "../msw/server";

const wrap = (ui: ReactNode) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

const mcp = (id: string): [string, McpServer] => [
  id,
  {
    id,
    name: id.toUpperCase(),
    server: { type: "stdio", command: "npx" },
    apps: {
      claude: false,
      codex: false,
      gemini: false,
      opencode: false,
      openclaw: false,
      hermes: false,
    },
  },
];

describe("EX-02 project MCP servers", () => {
  it("writes the selected server into the project and lists the variables to set", async () => {
    const calls: Array<{ app: string; serverIds: string[] }> = [];
    let state: ProjectMcpState = {
      projectDir: "/work/repo",
      claude: [{ id: "mine", managed: false }],
      gemini: [],
      requiredEnv: [],
    };
    server.use(
      http.post("http://tauri.local/pick_directory", () =>
        HttpResponse.json("/work/repo"),
      ),
      http.post("http://tauri.local/get_project_mcp", () =>
        HttpResponse.json(state),
      ),
      http.post("http://tauri.local/set_project_mcp", async ({ request }) => {
        const body = (await request.json()) as {
          app: string;
          serverIds: string[];
        };
        calls.push({ app: body.app, serverIds: body.serverIds });
        state = {
          ...state,
          claude: [
            { id: "mine", managed: false },
            ...body.serverIds.map((id) => ({ id, managed: true })),
          ],
          requiredEnv: ["GITHUB_PERSONAL_ACCESS_TOKEN"],
        };
        return HttpResponse.json(state);
      }),
    );

    wrap(
      <McpProjectDialog
        servers={[mcp("github"), mcp("mine")]}
        onClose={() => {}}
      />,
    );
    fireEvent.click(screen.getByText("mcp.project.choose"));
    await screen.findByDisplayValue("/work/repo");
    // A hand-written entry with the same id cannot be taken over.
    await waitFor(() =>
      expect(screen.getByText("mcp.project.handWritten")).toBeInTheDocument(),
    );
    const claudeMine = document.getElementById(
      "project-claude-mine",
    ) as HTMLButtonElement;
    expect(claudeMine).toBeDisabled();

    fireEvent.click(
      document.getElementById("project-claude-github") as HTMLElement,
    );
    await waitFor(() =>
      expect(calls).toEqual([{ app: "claude", serverIds: ["github"] }]),
    );
    expect(await screen.findByTestId("project-env")).toHaveTextContent(
      "GITHUB_PERSONAL_ACCESS_TOKEN",
    );
  });
});
