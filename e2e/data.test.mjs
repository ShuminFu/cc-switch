// Data scenarios in the real app (CCS-1407): a seeded session moved to the
// trash and restored from the session manager, and signed / tampered team
// bundles. Each group has its own home and app session.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { appGroup, t } from "./lib/app.mjs";
import {
  byText,
  claudeProvider,
  lit,
  tamperBundle,
  writeClaudeSession,
} from "./lib/util.mjs";

const SESSION_ID = "e2e00000-0000-4000-8000-000000000001";
const PROMPT = "E2E trash and restore check";

const state = {};

appGroup(
  "session trash and restore",
  {
    seed: (home) => {
      state.sessionFile = writeClaudeSession(home, {
        id: SESSION_ID,
        project: "work/e2e-project",
        prompt: PROMPT,
      });
    },
  },
  (step) => {
    step("lists the seeded session", async (app) => {
      await app.dismissFirstRun();
      await app.click(
        await app.find(
          `//*[@title=${lit(t("sessionManager.title"))}]`,
          "sessions button",
        ),
      );
      await app.waitFor("the seeded session", async () =>
        (await app.pageText()).includes(PROMPT),
      );
    });

    step("moves it to the trash", async (app) => {
      const item = await app.find(
        `(//*[contains(normalize-space(.), ${lit(PROMPT)})][not(.//*[contains(normalize-space(.), ${lit(PROMPT)})])])[1]`,
        "session item",
      );
      await app.click(item);
      await app.click(
        await app.find(
          `//button[normalize-space(.)=${lit(t("sessionManager.delete"))}]`,
          "delete session button",
        ),
      );
      await app.click(
        await app.find(
          `//*[@role='alertdialog' or @role='dialog']//button[normalize-space(.)=${lit(t("sessionManager.deleteConfirmAction"))}]`,
          "confirm delete",
        ),
      );
      await app.waitFor(
        "transcript moved out",
        async () => !fs.existsSync(state.sessionFile),
      );
      const trash = await app.invoke("list_session_trash");
      assert.ok(
        trash.some((e) => JSON.stringify(e).includes(SESSION_ID)),
        JSON.stringify(trash),
      );
    });

    step("restores it from the trash", async (app) => {
      await app.click(
        await app.find(
          `//button[@aria-label=${lit(t("sessionManager.trash.title"))}]`,
          "trash button",
        ),
      );
      await app.click(
        await app.find(
          `//*[@role='dialog']//button[normalize-space(.)=${lit(t("sessionManager.trash.restore"))}]`,
          "restore button",
        ),
      );
      await app.waitFor("transcript back in place", async () =>
        fs.existsSync(state.sessionFile),
      );
      assert.ok(fs.readFileSync(state.sessionFile, "utf8").includes(PROMPT));
      const trash = await app.invoke("list_session_trash");
      assert.ok(
        !trash.some((e) => JSON.stringify(e).includes(SESSION_ID)),
        JSON.stringify(trash),
      );
    });
  },
);

appGroup("signed and tampered team bundles", {}, (step) => {
  const files = {};
  const selection = {
    providers: [{ app: "claude", id: "team-shared" }],
    mcpServers: [],
    prompts: [],
    routing: [],
  };

  step("exports a signed bundle", async (app) => {
    await app.dismissFirstRun();
    await app.addClaudeProvider(
      claudeProvider("team-keep", "Team Keep", "http://127.0.0.1:9/keep"),
    );
    await app.addClaudeProvider(
      claudeProvider(
        "team-shared",
        "Team Shared Gateway",
        "http://127.0.0.1:9/shared",
      ),
    );
    await app.invoke("switch_provider", { app: "claude", id: "team-keep" });
    files.signed = path.join(app.home, "team.ccsbundle.json");
    files.tampered = path.join(app.home, "team-tampered.ccsbundle.json");
    const key = await app.invoke("export_team_bundle", {
      path: files.signed,
      name: "E2E team",
      selection,
      includeSecrets: false,
    });
    assert.ok(key.keyId, JSON.stringify(key));
    fs.writeFileSync(
      files.tampered,
      tamperBundle(fs.readFileSync(files.signed, "utf8")),
    );
    await app.invoke("delete_provider", { app: "claude", id: "team-shared" });
    await app.reload();
    await app.waitFor(
      "the shared provider removed",
      async () => !(await app.pageText()).includes("Team Shared Gateway"),
    );
  });

  step("rejects the tampered bundle", async (app) => {
    const previewError = await app.invokeError("preview_team_bundle", {
      path: files.tampered,
    });
    assert.match(previewError, /team_bundle\.bad_signature/);
    const importError = await app.invokeError("import_team_bundle", {
      path: files.tampered,
      selection,
      trustSigner: false,
      allowUnusualEnv: false,
    });
    assert.match(importError, /team_bundle\.bad_signature/);
    const providers = await app.invoke("get_providers", { app: "claude" });
    assert.ok(!JSON.stringify(providers).includes("team-shared"));
  });

  step("imports the signed bundle and shows its provider", async (app) => {
    const preview = await app.invoke("preview_team_bundle", {
      path: files.signed,
    });
    assert.equal(preview.ownKey, true, JSON.stringify(preview));
    assert.equal(preview.bundle.name, "E2E team");
    const result = await app.invoke("import_team_bundle", {
      path: files.signed,
      selection,
      trustSigner: false,
      allowUnusualEnv: false,
    });
    assert.equal(result.providers, 1, JSON.stringify(result));
    await app.reload();
    await app.waitFor("the imported provider card", async () =>
      (await app.pageText()).includes("Team Shared Gateway"),
    );
    await app.find(
      byText("*", "Team Shared Gateway"),
      "imported provider card",
    );
  });
});
