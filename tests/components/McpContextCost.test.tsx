import { beforeEach, describe, expect, it } from "vitest";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";
import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { McpContextCost, contextCost } from "@/components/mcp/McpContextCost";
import type { McpHealthResult } from "@/lib/api/mcpRegistry";
import type { McpServer } from "@/types";
import { mockCommand } from "../utils/mockCommand";

const server = (
  id: string,
  apps: Partial<Record<"claude" | "codex", boolean>>,
): [string, McpServer] => [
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
      grokbuild: false,
      "claude-desktop": false,
      ...apps,
    },
  },
];

const health = (id: string, contextTokens: number | null): McpHealthResult => ({
  serverId: id,
  status: contextTokens === null ? "failed" : "ok",
  serverName: null,
  tools: [],
  message: null,
  durationMs: 1,
  checkedAt: 1,
  signedIn: false,
  toolDefs: [],
  contextTokens,
});

const cache: Record<string, McpHealthResult> = {
  fs: health("fs", 1606),
  gh: health("gh", 4200),
  db: health("db", 368),
  broken: health("broken", null),
};

describe("OB-11 MCP context cost", () => {
  beforeEach(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  it("sums enabled servers per app, largest first", () => {
    const servers = [
      server("fs", { claude: true, codex: true }),
      server("gh", { claude: true }),
      server("db", { codex: true }),
      server("broken", { claude: true }),
      server("untested", { claude: true }),
    ];
    const claude = contextCost(servers, cache, "claude");
    expect(claude.total).toBe(1606 + 4200);
    expect(claude.servers.map((s) => s.id)).toEqual(["gh", "fs"]);
    expect(claude.unmeasured).toEqual(["BROKEN", "UNTESTED"]);
    const codex = contextCost(servers, cache, "codex");
    expect(codex.total).toBe(1606 + 368);
    expect(codex.servers.map((s) => s.id)).toEqual(["fs", "db"]);
  });

  it("updates the total when a server is toggled", async () => {
    mockCommand("get_mcp_health", cache);
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const wrap = (ui: ReactNode) => (
      <QueryClientProvider client={client}>{ui}</QueryClientProvider>
    );
    const before = [
      server("fs", { claude: true }),
      server("gh", { claude: false }),
    ];
    const { rerender } = render(
      wrap(<McpContextCost servers={before} appIds={["claude", "codex"]} />),
    );
    const total = await screen.findByTestId("mcp-context-cost-total");
    await waitFor(() => expect(total.textContent).toContain("1,606"));

    // Enabling gh for Claude adds its tool definitions.
    const after = [
      server("fs", { claude: true }),
      server("gh", { claude: true }),
    ];
    rerender(
      wrap(<McpContextCost servers={after} appIds={["claude", "codex"]} />),
    );
    await waitFor(() =>
      expect(
        screen.getByTestId("mcp-context-cost-total").textContent,
      ).toContain("5,806"),
    );
    // Largest server first in the breakdown.
    const names = screen.getAllByTitle(/^(FS|GH)$/).map((el) => el.textContent);
    expect(names).toEqual(["GH", "FS"]);
  });
});
