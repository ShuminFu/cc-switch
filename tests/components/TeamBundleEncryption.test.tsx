/**
 * CCS-1317: a team bundle with secrets is encrypted. Exporting it needs a
 * passphrase; opening it asks for the passphrase, which the preview and
 * the import then carry.
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { TeamBundlePreview } from "@/lib/api/teamBundles";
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
    secretsIncluded: true,
    providers: [],
    mcpServers: [],
    prompts: [],
  },
};

const previewBundle = vi.fn(async (_path: string, passphrase?: string) => {
  if (!passphrase) {
    throw new Error(
      "[team_bundle.passphrase_required] 此配置包已加密 (This bundle is encrypted)",
    );
  }
  return preview;
});
const importBundle = vi.fn(async (..._args: unknown[]) => ({
  providers: 0,
  mcpServers: 0,
  prompts: 0,
  routing: 0,
}));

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
    preview: (path: string, passphrase?: string) =>
      previewBundle(path, passphrase),
    import: (...args: unknown[]) => importBundle(...args),
  },
}));

import { TeamBundlesSection } from "@/components/settings/TeamBundlesSection";

describe("encrypted team bundles (CCS-1317)", () => {
  useEnLocale(["settings.lifecycle.bundles", "teamBundles", "common.cancel"]);

  it("asks for the passphrase and passes it to preview and import", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <TeamBundlesSection />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: /Import bundle/ }));
    const input = await screen.findByLabelText("Bundle passphrase");
    expect(screen.getByTestId("bundle-passphrase")).toHaveTextContent(
      "This bundle is encrypted",
    );
    fireEvent.change(input, { target: { value: "team passphrase" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await screen.findByText("This bundle contains API keys.");
    expect(previewBundle).toHaveBeenLastCalledWith(
      "/tmp/team.json",
      "team passphrase",
    );

    fireEvent.click(screen.getByRole("button", { name: "Import selected" }));
    await waitFor(() => expect(importBundle).toHaveBeenCalledTimes(1));
    expect(importBundle.mock.calls[0][4]).toBe("team passphrase");
  });
});
