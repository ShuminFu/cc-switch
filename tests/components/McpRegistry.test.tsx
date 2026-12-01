import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { McpRegistryDialog } from "@/components/mcp/McpRegistryDialog";
import { McpHealthControl } from "@/components/mcp/McpHealthBadge";
import {
  registryEntryToServer,
  type McpRegistryInfo,
} from "@/lib/api/mcpRegistry";
import { server } from "../msw/server";

const wrap = (ui: ReactNode) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

const registry: McpRegistryInfo = {
  source: "bundled",
  url: null,
  error: null,
  servers: [
    {
      id: "memory",
      name: "Memory",
      description: "Knowledge graph",
      tags: ["memory"],
      server: { type: "stdio", command: "npx", args: ["-y", "pkg"] },
    },
    {
      id: "fetch",
      name: "Fetch",
      description: "Web pages",
      tags: ["web"],
      server: { type: "stdio", command: "uvx", args: ["mcp-server-fetch"] },
    },
  ],
};

describe("PL-12 MCP registry", () => {
  it("lists, filters and hands an entry to the form without installing", async () => {
    let installs = 0;
    server.use(
      http.post("http://tauri.local/get_mcp_registry", () =>
        HttpResponse.json(registry),
      ),
      http.post("http://tauri.local/upsert_mcp_server", () => {
        installs += 1;
        return HttpResponse.json(null);
      }),
    );
    const onAdd = vi.fn();
    wrap(
      <McpRegistryDialog
        existingIds={["fetch"]}
        onAdd={onAdd}
        onClose={() => {}}
      />,
    );
    expect(await screen.findByText("Memory")).toBeInTheDocument();
    expect(screen.getByText("npx -y pkg")).toBeInTheDocument();
    // Already configured entries cannot be added twice.
    expect(screen.getByText("mcp.registry.added")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("mcp.registry.search"), {
      target: { value: "knowledge" },
    });
    expect(screen.queryByText("Fetch")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "mcp.registry.addNamed" }),
    );
    expect(onAdd).toHaveBeenCalledWith(registry.servers[0]);
    expect(installs).toBe(0);
  });

  it("drafts a server with no app enabled", () => {
    const draft = registryEntryToServer(registry.servers[0]);
    expect(Object.values(draft.apps).every((v) => v === false)).toBe(true);
    expect(draft.server).toEqual(registry.servers[0].server);
  });

  it("shows the cached status and updates it after a test", async () => {
    server.use(
      http.post("http://tauri.local/get_mcp_health", () =>
        HttpResponse.json({
          memory: {
            serverId: "memory",
            status: "timeout",
            serverName: null,
            tools: [],
            message: null,
            durationMs: 10000,
            checkedAt: 1,
          },
        }),
      ),
      http.post("http://tauri.local/test_mcp_server", () =>
        HttpResponse.json({
          serverId: "memory",
          status: "ok",
          serverName: "memory",
          tools: ["read_graph", "create_entities"],
          message: null,
          durationMs: 800,
          checkedAt: 2,
        }),
      ),
    );
    wrap(<McpHealthControl serverId="memory" />);
    const badge = await screen.findByTestId("mcp-health-memory");
    expect(badge).toHaveTextContent("mcp.health.status.timeout");
    fireEvent.click(screen.getByRole("button", { name: "mcp.health.test" }));
    await waitFor(() =>
      expect(screen.getByTestId("mcp-health-memory")).toHaveTextContent(
        "mcp.health.tools",
      ),
    );
    expect(screen.getByTestId("mcp-health-memory").title).toContain(
      "read_graph, create_entities",
    );
  });

  it("offers a sign-in for OAuth servers and shows them healthy afterwards (EX-04)", async () => {
    let signIns = 0;
    server.use(
      http.post("http://tauri.local/get_mcp_health", () =>
        HttpResponse.json({
          linear: {
            serverId: "linear",
            status: "needsSignIn",
            serverName: null,
            tools: [],
            message: "needs sign-in (OAuth)",
            durationMs: 30,
            checkedAt: 1,
            signedIn: false,
          },
        }),
      ),
      http.post("http://tauri.local/mcp_oauth_sign_in", () => {
        signIns += 1;
        return HttpResponse.json({
          serverId: "linear",
          status: "ok",
          serverName: "linear",
          tools: ["search_issues"],
          message: null,
          durationMs: 200,
          checkedAt: 2,
          signedIn: true,
        });
      }),
    );
    wrap(<McpHealthControl serverId="linear" />);
    expect(await screen.findByTestId("mcp-health-linear")).toHaveTextContent(
      "mcp.health.status.needsSignIn",
    );
    fireEvent.click(screen.getByText("mcp.health.signIn"));
    await waitFor(() =>
      expect(screen.getByTestId("mcp-health-linear")).toHaveTextContent(
        "mcp.health.tools",
      ),
    );
    expect(signIns).toBe(1);
    expect(screen.queryByText("mcp.health.signIn")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "mcp.health.signOut" }),
    ).toBeInTheDocument();
  });
});
