/**
 * CCS-1318: the full backup section exports with a passphrase, restores,
 * and offers to enter again the provider keys a restore could not resolve.
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { UnresolvedKeyRef } from "@/lib/api/fullBackup";
import { FullBackupSection } from "@/components/settings/FullBackupSection";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const missing: UnresolvedKeyRef = {
  app: "claude",
  providerId: "relay",
  providerName: "Relay",
  refId: "claude/relay/env.ANTHROPIC_AUTH_TOKEN",
  field: "env.ANTHROPIC_AUTH_TOKEN",
};
let unresolved: UnresolvedKeyRef[] = [];

const exportBackup = vi.fn(async (_passphrase: string) => ({
  providers: 1,
  historyEntries: 2,
  packs: 0,
  unresolvedKeyRefs: [],
}));
const restoreBackup = vi.fn(async (_passphrase?: string) => {
  unresolved = [missing];
  return {
    safetyBackup: "db_backup_1",
    settingsRestored: true,
    trustedKeysAdded: 0,
    historyEntries: 2,
    packsRestored: 0,
    unresolvedKeyRefs: [missing],
  };
});
const reenterKey = vi.fn(async (..._args: string[]) => {
  unresolved = [];
});

vi.mock("@/lib/api/fullBackup", () => ({
  fullBackupApi: {
    export: (passphrase: string) => exportBackup(passphrase),
    restore: (passphrase?: string) => restoreBackup(passphrase),
    unresolvedKeys: vi.fn(async () => unresolved),
    reenterKey: (...args: string[]) => reenterKey(...args),
  },
}));

describe("FullBackupSection (CCS-1318)", () => {
  useEnLocale(["fullBackup"]);

  const renderSection = () =>
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <FullBackupSection />
      </QueryClientProvider>,
    );

  it("exports only with a passphrase of at least eight characters", async () => {
    renderSection();
    const button = screen.getByRole("button", {
      name: "Export everything…",
    });
    const input = screen.getByLabelText("Passphrase for the export");
    fireEvent.change(input, { target: { value: "short" } });
    expect(button).toBeDisabled();
    fireEvent.change(input, { target: { value: "long enough" } });
    expect(button).not.toBeDisabled();
    fireEvent.click(button);
    await waitFor(() =>
      expect(exportBackup).toHaveBeenCalledWith("long enough"),
    );
  });

  it("reports unresolved keys after a restore and lets the user enter them", async () => {
    renderSection();
    fireEvent.click(
      screen.getByRole("button", { name: "Restore full backup…" }),
    );
    await waitFor(() => expect(restoreBackup).toHaveBeenCalledWith(undefined));
    const row = await screen.findByTestId("unresolved-key");
    expect(row).toHaveTextContent("Relay (claude) · env.ANTHROPIC_AUTH_TOKEN");

    fireEvent.change(
      screen.getByLabelText("Relay (claude) · env.ANTHROPIC_AUTH_TOKEN"),
      { target: { value: "sk-new" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "Save key" }));
    await waitFor(() =>
      expect(reenterKey).toHaveBeenCalledWith(
        "claude",
        "relay",
        "claude/relay/env.ANTHROPIC_AUTH_TOKEN",
        "sk-new",
      ),
    );
    await waitFor(() =>
      expect(screen.queryByTestId("unresolved-key")).toBeNull(),
    );
  });
});
