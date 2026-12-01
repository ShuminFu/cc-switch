import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse, type JsonBodyType } from "msw";
import type { ReactNode } from "react";
import { SyncMergePanel } from "@/components/settings/sync/SyncMergePanel";
import { TeamBundlesSection } from "@/components/settings/team/TeamBundlesSection";
import { KeyRotationSection } from "@/components/settings/team/KeyRotationSection";
import { ScheduledBackupSection } from "@/components/settings/team/ScheduledBackupSection";
import { GitExportSection } from "@/components/settings/team/GitExportSection";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

const url = (cmd: string) => `http://tauri.local/${cmd}`;
const json = (cmd: string, body: JsonBodyType) =>
  http.post(url(cmd), () => HttpResponse.json(body));

function wrap(node: ReactNode) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      {node}
    </QueryClientProvider>,
  );
}

const prefs = {
  deviceId: "dev-a",
  backgroundPoll: true,
  pollIntervalMinutes: 10,
};

const conflict = {
  key: "provider:claude/p1",
  kind: "provider",
  label: "Relay",
  localDeleted: false,
  remoteDeleted: false,
  localUpdatedAt: 1,
  remoteUpdatedAt: 2,
  remoteDevice: "laptop",
  fields: [{ field: "name", local: "Mine", remote: "Theirs" }],
};

describe("TS-01/02/05 sync panel", () => {
  it("shows conflicts and sends the chosen sides", async () => {
    const calls: unknown[] = [];
    server.use(
      json("get_sync_preferences", prefs),
      json("get_unsynced_change_count", 2),
      http.post(url("sync_now"), async ({ request }) => {
        const body = (await request.json()) as { resolutions?: unknown };
        calls.push(body.resolutions ?? null);
        return HttpResponse.json(
          calls.length === 1
            ? {
                status: "conflicts",
                appliedRemote: 1,
                keptLocal: 0,
                conflicts: [conflict],
                manifestHash: null,
              }
            : {
                status: "remoteApplied",
                appliedRemote: 1,
                keptLocal: 0,
                conflicts: [],
                manifestHash: "h",
              },
        );
      }),
    );
    wrap(<SyncMergePanel />);
    fireEvent.click(await screen.findByText("teamSync.syncNow"));
    expect(await screen.findByText("Relay")).toBeInTheDocument();
    expect(screen.getByText("Theirs")).toBeInTheDocument();
    const apply = screen.getByRole("button", {
      name: "teamSync.conflicts.apply",
    });
    expect(apply).toBeDisabled();
    fireEvent.click(screen.getByText("teamSync.conflicts.allRemote"));
    fireEvent.click(apply);
    await waitFor(() =>
      expect(calls).toEqual([null, { "provider:claude/p1": "remote" }]),
    );
  });

  it("has no snapshot toggle, saves preferences and asks for a rotated passphrase", async () => {
    const saved: unknown[] = [];
    const accepted: unknown[] = [];
    server.use(
      json("get_sync_preferences", prefs),
      json("get_unsynced_change_count", 0),
      http.post(url("set_sync_preferences"), async ({ request }) => {
        const body = (await request.json()) as { prefs: JsonBodyType };
        saved.push(body.prefs);
        return HttpResponse.json(body.prefs);
      }),
      http.post(url("accept_sync_passphrase"), async ({ request }) => {
        accepted.push(await request.json());
        return HttpResponse.json(null);
      }),
      json("sync_now", {
        status: "unchanged",
        appliedRemote: 0,
        keptLocal: 0,
        conflicts: [],
        manifestHash: null,
      }),
    );
    wrap(<SyncMergePanel />);
    // CA-12: merge is the only mode; the legacy toggle is gone.
    fireEvent.click(
      await screen.findByRole("switch", {
        name: "teamSync.background.title",
      }),
    );
    expect(
      screen.queryByRole("switch", { name: "teamSync.merge.title" }),
    ).not.toBeInTheDocument();
    await waitFor(() =>
      expect(saved).toEqual([{ ...prefs, backgroundPoll: false }]),
    );

    emitTauriEvent("sync-background-updated", { status: "passphraseRotated" });
    expect(
      await screen.findByText("teamSync.passphrase.promptTitle"),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("teamSync.passphrase.label"), {
      target: { value: "new-passphrase" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    await waitFor(() =>
      expect(accepted).toEqual([{ passphrase: "new-passphrase" }]),
    );
  });

  it("lists devices and rotates the passphrase", async () => {
    const rotated: unknown[] = [];
    server.use(
      json("get_sync_preferences", prefs),
      json("get_unsynced_change_count", 0),
      json("list_sync_devices", [
        {
          deviceId: "dev-a",
          name: "Desk",
          lastSeen: 1,
          appVersion: "3.17.0",
          platform: "linux",
          current: true,
          needsPassphrase: false,
        },
        {
          deviceId: "dev-b",
          name: "Old laptop",
          lastSeen: 1,
          appVersion: "3.16.0",
          platform: "macos",
          current: false,
          needsPassphrase: true,
        },
      ]),
      http.post(url("rotate_sync_passphrase"), async ({ request }) => {
        rotated.push(await request.json());
        return HttpResponse.json(null);
      }),
    );
    wrap(<SyncMergePanel />);
    fireEvent.click(await screen.findByText("teamSync.devices.show"));
    expect(await screen.findByText("Old laptop")).toBeInTheDocument();
    expect(
      screen.getByText("teamSync.devices.needsPassphrase"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByText("teamSync.devices.rotate"));
    fireEvent.change(screen.getByLabelText("teamSync.passphrase.label"), {
      target: { value: "rotated-pass" },
    });
    fireEvent.change(screen.getByLabelText("teamSync.passphrase.repeat"), {
      target: { value: "rotated-pass" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "teamSync.passphrase.rotateConfirm" }),
    );
    await waitFor(() =>
      expect(rotated).toEqual([{ newPassphrase: "rotated-pass" }]),
    );
  });
});

describe("TS-03 team bundles", () => {
  it("previews a bundle, asks for keys and applies the selection", async () => {
    const applied: unknown[] = [];
    server.use(
      json("list_team_subscriptions", [
        {
          id: "s1",
          name: "Acme",
          url: "https://acme.example/bundle.json",
          publicKey: "pk",
          bundleVersion: 1,
          team: "Acme",
          lastAppliedAt: 1,
          applied: {},
          appliedLocal: {},
          overrides: [],
        },
      ]),
      json("preview_team_bundle", {
        subscriptionId: "s1",
        team: "Acme",
        bundleVersion: 2,
        previousVersion: 1,
        items: [
          {
            key: "provider:claude/acme",
            kind: "provider",
            name: "Acme Relay",
            change: "added",
            localModified: false,
            overridden: false,
            selectedByDefault: true,
            requiredSecrets: ["env.ANTHROPIC_AUTH_TOKEN"],
            fields: [{ field: "name", local: null, remote: "Acme Relay" }],
          },
          {
            key: "prompt:claude/style",
            kind: "prompt",
            name: "Style",
            change: "changed",
            localModified: true,
            overridden: false,
            selectedByDefault: false,
            requiredSecrets: [],
            fields: [],
          },
          {
            key: "skill_repo:acme/skills",
            kind: "skill_repo",
            name: "acme/skills",
            change: "unchanged",
            localModified: false,
            overridden: false,
            selectedByDefault: false,
            requiredSecrets: [],
            fields: [],
          },
        ],
      }),
      http.post(url("apply_team_bundle"), async ({ request }) => {
        applied.push(await request.json());
        return HttpResponse.json({
          applied: ["provider:claude/acme"],
          removed: [],
          errors: [],
        });
      }),
    );
    wrap(<TeamBundlesSection />);
    fireEvent.click(await screen.findByText("teamSync.team.check"));
    expect((await screen.findAllByText("Acme Relay")).length).toBeGreaterThan(
      0,
    );
    expect(screen.getByText("teamSync.team.localModified")).toBeInTheDocument();
    expect(
      screen.getByText("teamSync.team.unchangedCount"),
    ).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("teamSync.team.secretFor"), {
      target: { value: "sk-member" },
    });
    fireEvent.click(screen.getByText("teamSync.team.apply"));
    await waitFor(() =>
      expect(applied).toEqual([
        {
          id: "s1",
          bundleVersion: 2,
          selected: ["provider:claude/acme"],
          secrets: {
            "provider:claude/acme": { "env.ANTHROPIC_AUTH_TOKEN": "sk-member" },
          },
          overrides: [],
        },
      ]),
    );
  });

  it("subscribes with a URL and public key", async () => {
    const subscribed: unknown[] = [];
    server.use(
      json("list_team_subscriptions", []),
      http.post(url("subscribe_team_bundle"), async ({ request }) => {
        subscribed.push(await request.json());
        return HttpResponse.json({ id: "s2" });
      }),
    );
    wrap(<TeamBundlesSection />);
    expect(await screen.findByText("teamSync.team.none")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("teamSync.team.url"), {
      target: { value: "https://x/b.json" },
    });
    fireEvent.change(screen.getByLabelText("teamSync.team.publicKey"), {
      target: { value: "pubkey" },
    });
    fireEvent.click(screen.getByText("teamSync.team.subscribe"));
    await waitFor(() =>
      expect(subscribed).toEqual([
        { name: "", url: "https://x/b.json", publicKey: "pubkey" },
      ]),
    );
  });
});

describe("TS-07 key rotation", () => {
  it("dry-runs and then rotates the picked key", async () => {
    const calls: unknown[] = [];
    server.use(
      json("list_api_key_usages", [
        {
          keyHash: "abc",
          masked: "sk-o••••7890",
          providers: [
            {
              app: "claude",
              id: "a",
              name: "Relay A",
              fields: ["env.ANTHROPIC_AUTH_TOKEN"],
              isCurrent: true,
            },
          ],
        },
      ]),
      http.post(url("rotate_api_key"), async ({ request }) => {
        const body = (await request.json()) as {
          keyHash: string;
          newKey: string;
          dryRun: boolean;
        };
        calls.push(body);
        return HttpResponse.json({
          dryRun: body.dryRun,
          affected: [
            {
              app: "claude",
              id: "a",
              name: "Relay A",
              fields: ["env.ANTHROPIC_AUTH_TOKEN"],
              isCurrent: true,
            },
          ],
          updated: body.dryRun ? 0 : 1,
          keychainEntriesRemoved: body.dryRun ? 0 : 1,
          errors: [],
        });
      }),
    );
    wrap(<KeyRotationSection />);
    fireEvent.click(screen.getByText("teamSync.keys.open"));
    fireEvent.click(await screen.findByText("sk-o••••7890"));
    expect(await screen.findByTestId("key-affected")).toHaveTextContent(
      "Relay A",
    );
    fireEvent.change(screen.getByLabelText("teamSync.keys.newKey"), {
      target: { value: "sk-new" },
    });
    fireEvent.click(screen.getByText("teamSync.keys.rotate"));
    await waitFor(() =>
      expect(calls).toEqual([
        { keyHash: "abc", newKey: "", dryRun: true },
        { keyHash: "abc", newKey: "sk-new", dryRun: false },
      ]),
    );
  });
});

describe("TS-06 / TS-04 settings", () => {
  it("saves the backup schedule and restores a backup", async () => {
    const saved: unknown[] = [];
    const restored: unknown[] = [];
    server.use(
      json("get_scheduled_backup_settings", {
        enabled: false,
        folder: "/backups",
        intervalHours: 24,
        retain: 7,
        passphraseSet: true,
        lastBackupAt: null,
        lastError: null,
      }),
      json("list_scheduled_backups", [
        {
          fileName: "cc-switch-backup-20261130-120000-000.ccsbak",
          path: "/backups/x",
          sizeBytes: 4096,
          createdAt: 1,
        },
      ]),
      http.post(url("set_scheduled_backup_settings"), async ({ request }) => {
        saved.push(await request.json());
        return HttpResponse.json({
          enabled: true,
          folder: "/backups",
          intervalHours: 24,
          retain: 7,
          passphraseSet: true,
          lastBackupAt: null,
          lastError: null,
        });
      }),
      http.post(url("restore_scheduled_backup"), async ({ request }) => {
        restored.push(await request.json());
        return HttpResponse.json("db_backup_1");
      }),
    );
    wrap(<ScheduledBackupSection />);
    fireEvent.click(
      await screen.findByRole("switch", { name: "teamSync.backup.title" }),
    );
    await waitFor(() =>
      expect(saved).toEqual([
        {
          enabled: true,
          folder: "/backups",
          intervalHours: 24,
          retain: 7,
        },
      ]),
    );
    fireEvent.click(await screen.findByText("teamSync.backup.restore"));
    const confirm = await screen.findAllByText("teamSync.backup.restore");
    fireEvent.click(confirm[confirm.length - 1]);
    await waitFor(() =>
      expect(restored).toEqual([
        { fileName: "cc-switch-backup-20261130-120000-000.ccsbak" },
      ]),
    );
  });

  it("exports the configuration to git", async () => {
    let exported = 0;
    server.use(
      json("get_git_export_settings", {
        enabled: false,
        repoPath: "/repo",
        gitAvailable: true,
        lastExportAt: null,
        lastError: null,
      }),
      http.post(url("run_git_export"), () => {
        exported += 1;
        return HttpResponse.json({
          path: "/repo",
          written: 3,
          removed: 0,
          git: true,
          committed: true,
        });
      }),
    );
    wrap(<GitExportSection />);
    expect(
      await screen.findByText("teamSync.git.gitFound"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("teamSync.git.exportNow"));
    await waitFor(() => expect(exported).toBe(1));
  });
});
