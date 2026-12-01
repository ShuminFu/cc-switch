// UX-04: vault / keychain state in the settings card and the health check,
// and a warning before a restore would leave references unresolved.
import { QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { http, HttpResponse } from "msw";
import type { ReactElement } from "react";
import { describe, expect, it } from "vitest";
import { ProviderSecretsCard } from "@/components/settings/ProviderSecretsCard";
import { HealthCheckPanel } from "@/components/settings/HealthCheckPanel";
import { BackupListSection } from "@/components/settings/BackupListSection";
import type { SecretVaultStatus } from "@/lib/api/settings";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

function mockVault(status: SecretVaultStatus) {
  server.use(
    http.post("http://tauri.local/get_secret_vault_status", () =>
      HttpResponse.json(status),
    ),
    http.post("http://tauri.local/get_provider_secrets_vault_status", () =>
      HttpResponse.json({
        enabled: status.mode !== "database",
        active: status.mode === "keychain",
      }),
    ),
    http.post("http://tauri.local/run_health_check", () =>
      HttpResponse.json({
        appVersion: "1",
        os: "linux",
        generatedAt: "",
        checks: [{ id: "configDir", status: "ok", detail: "/x" }],
      }),
    ),
  );
}

function renderUi(ui: ReactElement) {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      {ui}
    </QueryClientProvider>,
  );
}

const cases: Array<[SecretVaultStatus["mode"], string]> = [
  ["keychain", "settings.providerSecrets.modeKeychain"],
  ["database", "settings.providerSecrets.modeDatabase"],
  ["keyUnavailable", "settings.providerSecrets.modeKeyUnavailable"],
];

describe("secret vault state (UX-04)", () => {
  it.each(cases)("settings card shows the %s state", async (mode, text) => {
    mockVault({ mode, references: 2, unresolvedReferences: 0 });
    renderUi(<ProviderSecretsCard />);
    const line = await screen.findByText(text);
    expect(line).toHaveAttribute("data-mode", mode);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("settings card explains how to recover unresolved references", async () => {
    mockVault({
      mode: "keyUnavailable",
      references: 3,
      unresolvedReferences: 3,
    });
    renderUi(<ProviderSecretsCard />);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("settings.providerSecrets.unresolved");
    expect(alert).toHaveTextContent("settings.providerSecrets.recovery");
  });

  it.each(cases)("health check shows the %s state", async (mode, text) => {
    mockVault({ mode, references: 0, unresolvedReferences: 0 });
    renderUi(<HealthCheckPanel />);
    const row = await screen.findByTestId("health-secret-vault");
    expect(within(row).getByText(text)).toBeInTheDocument();
    // a key that cannot be used counts as a problem
    if (mode === "keyUnavailable") {
      expect(
        await screen.findByText("settings.health.problems"),
      ).toBeInTheDocument();
    } else {
      expect(
        await screen.findByText("settings.health.allGood"),
      ).toBeInTheDocument();
    }
  });

  it("warns before restoring a backup with unresolvable references", async () => {
    mockVault({ mode: "keychain", references: 0, unresolvedReferences: 0 });
    const checked: string[] = [];
    server.use(
      http.post("http://tauri.local/list_db_backups", () =>
        HttpResponse.json([
          {
            filename: "db_backup_20260101_000000.db",
            sizeBytes: 10,
            createdAt: "2026-01-01T00:00:00Z",
          },
          {
            filename: "db_backup_20260102_000000.db",
            sizeBytes: 10,
            createdAt: "2026-01-02T00:00:00Z",
          },
        ]),
      ),
      http.post(
        "http://tauri.local/check_backup_secret_references",
        async ({ request }) => {
          const { filename } = (await request.json()) as { filename: string };
          checked.push(filename);
          return HttpResponse.json(filename.includes("0101") ? 2 : 0);
        },
      ),
    );
    renderUi(<BackupListSection onSettingsChange={() => {}} />);

    const restoreButtons = await screen.findAllByRole("button", {
      name: "settings.backupManager.restore",
    });
    // listed in backend order: [0] is 0101 (unresolved), [1] is 0102 (clean)
    fireEvent.click(restoreButtons[1]);
    await screen.findByText("settings.backupManager.confirmTitle");
    await waitFor(() =>
      expect(checked).toContain("db_backup_20260102_000000.db"),
    );
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("restore-unresolved-secrets")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    fireEvent.click(restoreButtons[0]);
    expect(
      await screen.findByTestId("restore-unresolved-secrets"),
    ).toHaveTextContent("settings.backupManager.restoreUnresolvedSecrets");
    expect(checked).toContain("db_backup_20260101_000000.db");
  });
});
