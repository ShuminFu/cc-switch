import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse, type JsonBodyType } from "msw";
import type { ReactNode } from "react";
import { FolderSyncSection } from "@/components/settings/sync/FolderSyncSection";
import { TeamPolicySection } from "@/components/settings/team/TeamPolicySection";
import { TeamJoinDialog } from "@/components/settings/team/TeamJoinDialog";
import { TeamSigningSection } from "@/components/settings/team/TeamSigningSection";
import { BudgetsPanel } from "@/components/usage/BudgetsPanel";
import { buildTeamJoinLink } from "@/lib/api/collab";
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

const noLocks = {
  budgetIds: [],
  budgetTeams: {},
  routingRuleIds: {},
  proxyFields: [],
};

describe("CL-06 folder sync", () => {
  it("shows conflict copies and saves the folder", async () => {
    const saved: unknown[] = [];
    server.use(
      json("get_folder_sync_settings", {
        enabled: true,
        path: "/Users/me/Dropbox/cc",
        autoSync: true,
        lastSyncAt: 1_800_000_000,
        lastError: null,
        conflictCopies: ["manifest (1).json"],
      }),
      http.post(url("set_folder_sync_settings"), async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>;
        saved.push(body);
        return HttpResponse.json({
          ...body,
          lastSyncAt: null,
          lastError: null,
          conflictCopies: [],
        });
      }),
    );
    wrap(<FolderSyncSection />);
    expect(await screen.findByText("manifest (1).json")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("teamSync.folder.path"), {
      target: { value: "/Users/me/iCloud/cc" },
    });
    fireEvent.click(screen.getByText("common.save"));
    await waitFor(() =>
      expect(saved).toEqual([
        { enabled: true, path: "/Users/me/iCloud/cc", autoSync: true },
      ]),
    );
  });
});

describe("CL-02 team policies", () => {
  it("lists violations", async () => {
    server.use(
      json("get_team_policy_status", {
        locks: { ...noLocks, budgetIds: ["b1"], budgetTeams: { b1: "Acme" } },
        violations: [
          {
            subscriptionId: "s1",
            team: "Acme",
            kind: "base_url",
            item: "claude/other",
            detail: "Other: https://evil.example",
          },
        ],
      }),
    );
    wrap(<TeamPolicySection />);
    expect(await screen.findByTestId("policy-violation")).toHaveTextContent(
      "teamSync.policy.violation.base_url",
    );
  });

  it("locks policy budgets in the budget list", async () => {
    const budget = {
      id: "b1",
      name: "Team cap",
      scope: "global",
      app: null,
      providerId: null,
      period: "monthly",
      amountUsd: 100,
      thresholds: [50, 80, 100],
      action: "notify",
      enabled: true,
    };
    server.use(
      json("get_budgets", [
        {
          budget,
          spentUsd: 1,
          percent: 1,
          windowStart: 0,
          windowEnd: 1,
          sessionId: null,
        },
      ]),
      json("get_team_policy_status", {
        locks: { ...noLocks, budgetIds: ["b1"], budgetTeams: { b1: "Acme" } },
        violations: [],
      }),
    );
    wrap(<BudgetsPanel />);
    expect(await screen.findByTestId("budget-locked")).toBeInTheDocument();
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "usage.budgets.delete" }),
      ).toBeDisabled(),
    );
  });
});

describe("CL-04 / CL-05 join links and signing", () => {
  it("builds a join link with an encoded key", () => {
    const link = buildTeamJoinLink(
      "https://example.com/b.json",
      "dW50cnVzdGVk+/=",
      "Acme",
    );
    expect(link).toBe(
      "ccswitch://v1/team?url=https%3A%2F%2Fexample.com%2Fb.json&pubkey=dW50cnVzdGVk%2B%2F%3D&name=Acme",
    );
  });

  it("opens the diff from a join link, then subscribes and applies", async () => {
    const calls: string[] = [];
    const preview = {
      subscriptionId: "",
      team: "Acme",
      bundleVersion: 2,
      previousVersion: null,
      policy: null,
      items: [
        {
          key: "mcp:docs",
          kind: "mcp",
          name: "Docs",
          change: "added",
          localModified: false,
          overridden: false,
          selectedByDefault: true,
          requiredSecrets: [],
          fields: [],
        },
      ],
    };
    server.use(
      http.post(url("preview_team_join"), async ({ request }) => {
        calls.push(`preview ${JSON.stringify(await request.json())}`);
        return HttpResponse.json(preview);
      }),
      http.post(url("subscribe_team_bundle"), async ({ request }) => {
        calls.push(`subscribe ${JSON.stringify(await request.json())}`);
        return HttpResponse.json({ id: "s9", name: "Acme" });
      }),
      http.post(url("apply_team_bundle"), async ({ request }) => {
        calls.push(`apply ${JSON.stringify(await request.json())}`);
        return HttpResponse.json({
          applied: ["mcp:docs"],
          removed: [],
          errors: [],
        });
      }),
    );
    wrap(<TeamJoinDialog />);
    emitTauriEvent("deeplink-import", {
      version: "v1",
      resource: "team",
      name: "Acme",
      teamUrl: "https://example.com/b.json",
      publicKey: "KEY",
    });
    fireEvent.click(await screen.findByText("teamSync.join.confirm"));
    await waitFor(() => expect(calls).toHaveLength(3));
    expect(calls[0]).toBe(
      'preview {"url":"https://example.com/b.json","publicKey":"KEY"}',
    );
    expect(calls[1]).toContain('"publicKey":"KEY"');
    expect(calls[2]).toContain('"selected":["mcp:docs"]');
  });

  it("generates a signing key with the passphrase", async () => {
    const generated: unknown[] = [];
    server.use(
      json("get_team_signing_key", null),
      http.post(url("generate_team_signing_key"), async ({ request }) => {
        generated.push(await request.json());
        return HttpResponse.json({
          publicKey: "PUB",
          publicKeyLine: "RW",
          keyId: "0011223344556677",
          createdAt: 1,
        });
      }),
    );
    wrap(<TeamSigningSection />);
    fireEvent.change(
      await screen.findByLabelText("teamSync.signing.passphrase"),
      { target: { value: "long-passphrase" } },
    );
    fireEvent.click(screen.getByText("teamSync.signing.generate"));
    await waitFor(() =>
      expect(generated).toEqual([
        { passphrase: "long-passphrase", replace: false },
      ]),
    );
    expect(
      await screen.findByText("teamSync.signing.keyId"),
    ).toBeInTheDocument();
  });
});
