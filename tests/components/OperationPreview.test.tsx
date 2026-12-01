/**
 * Dry run in the review dialogs (CCS-1303): profile apply, project bind,
 * backup restore and team-bundle import show the redacted file diffs and
 * the row diff from `preview_operation` before anything is written.
 */
import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeAll, describe, expect, it, vi } from "vitest";
import OperationPreviewPanel from "@/components/preview/OperationPreviewPanel";
import { ProjectBindingsSection } from "@/components/settings/ProjectBindingsSection";
import { BackupListSection } from "@/components/settings/BackupListSection";
import { BundleImportReview } from "@/components/settings/BundleImportReview";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import type { TeamBundlePreview } from "@/lib/api/teamBundles";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const TAURI = "http://tauri.local";

beforeAll(() => {
  // Radix Select and cmdk scroll the active option into view.
  if (!Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = () => {};
  }
});

const PREVIEW = {
  files: [
    {
      path: "/home/u/.claude/settings.json",
      existed: true,
      deleted: false,
      changed: true,
      diff: '@@ -1 +1 @@\n-"token": "sk-***old"\n+"token": "sk-***new"\n',
      before: null,
      after: null,
    },
    {
      path: "/home/u/.claude/unchanged.json",
      existed: true,
      deleted: false,
      changed: false,
      diff: "",
      before: null,
      after: null,
    },
  ],
  rows: [
    { table: "providers", key: "claude/relay", change: "changed" },
    { table: "settings", key: "current_provider_claude", change: "added" },
  ],
  warnings: ["MCP server foo is skipped"],
  stopsProxy: true,
};

/** Records every preview request and answers with `PREVIEW`. */
function capturePreviews() {
  const requests: Array<{ op: Record<string, unknown>; reveal: boolean }> = [];
  server.use(
    http.post(`${TAURI}/preview_operation`, async ({ request }) => {
      requests.push(
        (await request.json()) as {
          op: Record<string, unknown>;
          reveal: boolean;
        },
      );
      return HttpResponse.json(PREVIEW);
    }),
  );
  return requests;
}

const wrap = (children: ReactNode) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {children}
  </QueryClientProvider>
);

describe("operation preview (CCS-1303)", () => {
  useEnLocale([
    "operationPreview.title",
    "operationPreview.stopsProxy",
    "operationPreview.rowsTitle",
    "operationPreview.change.added",
    "operationPreview.change.changed",
    "operationPreview.profileApply.confirm",
    "secretReveal.reveal",
    "secretReveal.confirm",
    "projectBindings.bind",
    "settings.backupManager.restore",
    "teamBundles.import",
    "common.cancel",
  ]);

  it("lists changed files, row changes, warnings and the proxy notice", async () => {
    const requests = capturePreviews();
    render(
      wrap(
        <OperationPreviewPanel
          op={{ kind: "backupRestore", filename: "db_backup_1.db" }}
        />,
      ),
    );
    expect(await screen.findAllByTestId("preview-file")).toHaveLength(1);
    expect(screen.getByText("/home/u/.claude/settings.json")).toBeTruthy();
    expect(screen.queryByText("/home/u/.claude/unchanged.json")).toBeNull();
    expect(screen.getByText("Database rows (2)")).toBeTruthy();
    const rows = screen.getByTestId("preview-rows");
    expect(rows).toHaveTextContent("changedproviders");
    expect(rows).toHaveTextContent("current_provider_claude");
    expect(screen.getByText("MCP server foo is skipped")).toBeTruthy();
    expect(
      screen.getByText(/stops the local proxy's takeover/),
    ).toBeInTheDocument();
    expect(requests[0]).toEqual({
      op: { kind: "backupRestore", filename: "db_backup_1.db" },
      reveal: false,
    });

    // Revealing secrets asks first, then fetches the unmasked diff.
    fireEvent.click(screen.getByRole("button", { name: "Reveal secrets" }));
    fireEvent.click(await screen.findByRole("button", { name: "Reveal" }));
    await waitFor(() => expect(requests.at(-1)?.reveal).toBe(true));
  });

  it("previews a project binding before binding", async () => {
    const requests = capturePreviews();
    let bound: unknown;
    server.use(
      http.post(`${TAURI}/get_providers`, () =>
        HttpResponse.json({
          relay: { id: "relay", name: "Relay", settingsConfig: {} },
        }),
      ),
      http.post(`${TAURI}/bind_project_provider`, async ({ request }) => {
        bound = await request.json();
        return HttpResponse.json(null);
      }),
    );
    const user = userEvent.setup();
    render(wrap(<ProjectBindingsSection />));
    await user.click(
      screen.getByRole("combobox", { name: "projectBindings.provider" }),
    );
    await user.click(await screen.findByRole("option", { name: "Relay" }));
    fireEvent.change(screen.getByLabelText("projectBindings.directory"), {
      target: { value: "/work/app" },
    });
    await user.click(screen.getByRole("button", { name: "Bind" }));

    expect(await screen.findByTestId("operation-preview")).toBeInTheDocument();
    await screen.findAllByTestId("preview-file");
    expect(requests[0].op).toEqual({
      kind: "projectBind",
      path: "/work/app",
      app: "claude",
      providerId: "relay",
      mode: "projectLocal",
      excludeFromGit: false,
    });
    // Nothing is bound until the review is confirmed.
    expect(bound).toBeUndefined();
    const dialog = screen.getByRole("dialog");
    await user.click(
      Array.from(dialog.querySelectorAll("button")).find(
        (b) => b.textContent === "Bind",
      )!,
    );
    await waitFor(() =>
      expect(bound).toMatchObject({
        path: "/work/app",
        app: "claude",
        providerId: "relay",
      }),
    );
  });

  it("previews a backup restore in the confirmation", async () => {
    const requests = capturePreviews();
    server.use(
      http.post(`${TAURI}/list_db_backups`, () =>
        HttpResponse.json([
          {
            filename: "db_backup_20260101_120000.db",
            sizeBytes: 2048,
            createdAt: "2026-01-01T12:00:00Z",
          },
        ]),
      ),
    );
    render(wrap(<BackupListSection onSettingsChange={vi.fn()} />));
    fireEvent.click(await screen.findByRole("button", { name: /Restore/ }));
    await screen.findAllByTestId("preview-file");
    expect(requests[0].op).toEqual({
      kind: "backupRestore",
      filename: "db_backup_20260101_120000.db",
    });
  });

  it("previews a team-bundle import with the current selection", async () => {
    const requests = capturePreviews();
    const preview: TeamBundlePreview = {
      keyId: "ABCD",
      publicKey: "pk",
      ownKey: false,
      trusted: true,
      unusualEnvKeys: [],
      bundle: {
        format: "cc-switch-team-bundle",
        version: 1,
        name: "team",
        createdAt: "2026-01-01T00:00:00Z",
        secretsIncluded: false,
        providers: [
          {
            app: "claude",
            provider: {
              id: "relay",
              name: "Relay",
              settingsConfig: {},
            },
          },
        ],
        mcpServers: [],
        prompts: [],
        routing: [],
      },
    } as unknown as TeamBundlePreview;
    render(
      wrap(
        <BundleImportReview
          path="/tmp/team.json"
          preview={preview}
          onClose={vi.fn()}
        />,
      ),
    );
    await screen.findAllByTestId("preview-file");
    expect(requests[0].op).toEqual({
      kind: "teamBundleImport",
      path: "/tmp/team.json",
      selection: {
        providers: [{ app: "claude", id: "relay" }],
        mcpServers: [],
        prompts: [],
        routing: [],
      },
      trustSigner: false,
      allowUnusualEnv: false,
    });

    // Unselecting the provider previews the new selection.
    fireEvent.click(screen.getAllByRole("checkbox")[0]);
    await waitFor(() =>
      expect(
        (requests.at(-1)?.op.selection as { providers: unknown[] }).providers,
      ).toEqual([]),
    );
  });

  it("reviews a profile apply before applying it", async () => {
    const requests = capturePreviews();
    let applied: unknown;
    server.use(
      http.post(`${TAURI}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [
            {
              id: "p1",
              name: "Work",
              payload: {
                providers: {
                  claude: null,
                  "claude-desktop": null,
                  codex: null,
                },
                mcp: { claude: null, "claude-desktop": null, codex: null },
                skills: { claude: null, "claude-desktop": null, codex: null },
                prompts: { claude: null, "claude-desktop": null, codex: null },
              },
            },
          ],
          currentIds: { claude: null, claudeDesktop: null, codex: null },
        }),
      ),
      http.post(`${TAURI}/apply_profile`, async ({ request }) => {
        applied = await request.json();
        return HttpResponse.json(true);
      }),
    );
    const user = userEvent.setup();
    render(wrap(<ProfileSwitcher activeApp="claude" />));
    await user.click(screen.getByRole("button", { expanded: false }));
    await user.click(await screen.findByRole("option", { name: /Work/ }));

    await screen.findAllByTestId("preview-file");
    expect(requests[0].op).toEqual({
      kind: "profileApply",
      profileId: "p1",
      scope: "claude",
    });
    expect(applied).toBeUndefined();
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(applied).toEqual({ id: "p1", scope: "claude" }));
    await waitFor(() =>
      expect(screen.queryByTestId("operation-preview")).toBeNull(),
    );
  });
});
