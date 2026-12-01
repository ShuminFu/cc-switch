import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { BundleSelection, TeamBundlePreview } from "@/lib/api/teamBundles";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const preview: TeamBundlePreview = {
  keyId: "ABCD",
  publicKey: "pk",
  ownKey: true,
  trusted: true,
  unusualEnvKeys: [],
  bundle: {
    format: "cc-switch-team-bundle",
    version: 1,
    name: "team",
    createdAt: "2026-01-01T00:00:00Z",
    secretsIncluded: false,
    providers: [],
    mcpServers: [],
    prompts: [],
    routing: [
      {
        app: "claude",
        rules: [
          {
            name: "large",
            enabled: true,
            when: { model: "*-large" },
            providers: ["relay-a"],
            model: "upstream-large",
          },
        ],
        aliases: [{ alias: "fast", model: "upstream-small" }],
      },
    ],
  },
};

const importBundle = vi.fn(
  async (_path: string, _selection: BundleSelection) => ({
    providers: 0,
    mcpServers: 0,
    prompts: 0,
    routing: 1,
  }),
);

vi.mock("@/lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api")>()),
  providersApi: {
    getAll: vi.fn(async () => ({})),
    getCurrent: vi.fn(async () => ""),
  },
  settingsApi: {
    openFileDialog: vi.fn(async () => "/tmp/team.json"),
    saveFileDialog: vi.fn(async () => null),
  },
}));
vi.mock("@/lib/api/mcp", () => ({
  mcpApi: { getAllServers: vi.fn(async () => ({})) },
}));
vi.mock("@/lib/api/prompts", () => ({
  promptsApi: { getPrompts: vi.fn(async () => ({})) },
}));
vi.mock("@/lib/api/teamBundles", () => ({
  teamBundlesApi: {
    getSigningKey: vi.fn(async () => null),
    listTrustedKeys: vi.fn(async () => []),
    preview: vi.fn(async () => preview),
    import: (path: string, selection: BundleSelection) =>
      importBundle(path, selection),
  },
}));

import { TeamBundlesSection } from "@/components/settings/TeamBundlesSection";

describe("TeamBundlesSection routing rules (CCS-702)", () => {
  useEnLocale([
    "teamBundles.openBundle",
    "teamBundles.routing",
    "teamBundles.routingReplaces",
    "teamBundles.import",
  ]);

  it("reviews routing rules and imports them only when selected", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <TeamBundlesSection />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: /Import bundle/ }));
    await screen.findByText("Routing rules");
    // The review shows the rule and the alias.
    expect(screen.getByText(/large → relay-a \(upstream-large\)/)).toBeTruthy();
    expect(screen.getByText("fast = upstream-small")).toBeTruthy();

    const routingBox = screen.getAllByRole("checkbox")[0];
    expect(routingBox.getAttribute("aria-checked")).toBe("false");

    // Not selected: the import leaves the routing policy alone.
    fireEvent.click(screen.getByRole("button", { name: "Import selected" }));
    await waitFor(() => expect(importBundle).toHaveBeenCalledTimes(1));
    expect(importBundle.mock.calls[0][1].routing).toEqual([]);
  });

  it("sends the app when the routing rules are selected", async () => {
    importBundle.mockClear();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <TeamBundlesSection />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: /Import bundle/ }));
    await screen.findByText("Routing rules");
    fireEvent.click(screen.getAllByRole("checkbox")[0]);
    fireEvent.click(screen.getByRole("button", { name: "Import selected" }));
    await waitFor(() => expect(importBundle).toHaveBeenCalledTimes(1));
    expect(importBundle.mock.calls[0][1].routing).toEqual(["claude"]);
  });
});
