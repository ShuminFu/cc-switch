// CA-11: SQL export and import round trip. The Settings → Data buttons open
// native file dialogs that WebDriver cannot drive, so the spec calls the same
// backend commands through the page's IPC bridge and checks the result in the
// UI: a provider deleted after the export comes back with the import.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { $, browser, expect } from "@wdio/globals";
import { ipc } from "../support/app.ts";
import { PROVIDERS, currentHome } from "../support/home.ts";

const card = (id: string) => $(`[data-testid="provider-card-${id}"]`);

describe("import / export", () => {
  it("restores a deleted provider from an SQL backup", async () => {
    const backup = join(currentHome(), "e2e-backup.sql");
    await card(PROVIDERS.beta.id).waitForDisplayed({ timeout: 60_000 });

    await ipc("export_config_to_file", {
      filePath: backup,
      includeSecrets: false,
    });
    expect(existsSync(backup)).toBe(true);
    const sql = readFileSync(backup, "utf8");
    expect(sql).toContain(PROVIDERS.beta.name);
    // Exported without secrets.
    expect(sql).not.toContain(`sk-${PROVIDERS.beta.id}-placeholder`);

    await ipc("delete_provider", { id: PROVIDERS.beta.id, app: "claude" });
    await browser.refresh();
    await card(PROVIDERS.alpha.id).waitForDisplayed({ timeout: 60_000 });
    await expect(card(PROVIDERS.beta.id)).not.toBeExisting();

    await ipc("import_config_from_file", { filePath: backup });
    await browser.refresh();
    await expect(card(PROVIDERS.beta.id)).toBeDisplayed();
  });
});
