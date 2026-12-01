// Switching scenarios in the real app (CCS-1407): the CLI companion against
// the running app's home, a Ctrl+K palette switch, and preview -> confirm ->
// history -> revert. Each group has its own home and app session.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { APP, appGroup, t } from "./lib/app.mjs";
import { byText, claudeProvider, lit } from "./lib/util.mjs";

const liveSettings = (app) => path.join(app.home, ".claude", "settings.json");
const liveBaseUrl = (app) => {
  try {
    return JSON.parse(fs.readFileSync(liveSettings(app), "utf8")).env
      ?.ANTHROPIC_BASE_URL;
  } catch {
    return undefined;
  }
};

appGroup("CLI against the running app", {}, (step) => {
  step("lists the providers the UI added", async (app) => {
    await app.dismissFirstRun();
    await app.addClaudeProvider(
      claudeProvider("cli-a", "CLI Alpha", "http://127.0.0.1:9/a"),
    );
    await app.addClaudeProvider(
      claudeProvider("cli-b", "CLI Bravo", "http://127.0.0.1:9/b"),
    );
    await app.invoke("switch_provider", { app: "claude", id: "cli-a" });
    await app.reload();

    const list = app.cli(["list", "--app", "claude", "--json"]);
    assert.equal(list.status, 0, `${APP} list: ${list.stderr}`);
    const rows = JSON.parse(list.stdout);
    const ids = rows.map((r) => r.id);
    assert.ok(ids.includes("cli-a") && ids.includes("cli-b"), list.stdout);
    assert.equal(rows.find((r) => r.id === "cli-a").current, true, list.stdout);

    const plain = app.cli(["list", "--app", "claude"]);
    assert.match(plain.stdout, /\* CLI Alpha {2}\(cli-a\)/);
  });

  step("switches from the CLI and the UI follows", async (app) => {
    const used = app.cli(["use", "cli-b", "--app", "claude"]);
    assert.equal(used.status, 0, used.stderr);
    assert.match(used.stdout, /Switched claude to CLI Bravo \(cli-b\)/);
    assert.equal(await app.currentProvider(), "cli-b");
    // The running app was told: no reload needed for the card to move.
    await app.waitFor("CLI Bravo in use in the UI", () =>
      app.providerCardInUse("CLI Bravo", ["CLI Alpha"]),
    );
  });

  step("reports the status of the running app", async (app) => {
    const status = app.cli(["status", "--json"]);
    assert.equal(status.status, 0, status.stderr);
    const value = JSON.parse(status.stdout);
    const claude = value.apps.find((a) => a.app === "claude");
    assert.equal(claude.currentId, "cli-b", status.stdout);
    assert.equal(value.proxy.running, false);

    const text = app.cli(["status"]);
    assert.match(text.stdout, /claude\s+CLI Bravo \(cli-b\)/);
    // The direct mode is refused while the app holds the lock (CCS-1022).
    const direct = app.cli(["status", "--direct"]);
    assert.notEqual(direct.status, 0, direct.stdout);
  });
});

appGroup(
  "palette, switch preview, history and revert",
  { settings: { switchPreviewMode: "always" } },
  (step) => {
    step("prepares two providers", async (app) => {
      await app.dismissFirstRun();
      await app.addClaudeProvider(
        claudeProvider("pal-a", "Palette Alpha", "http://127.0.0.1:9/alpha"),
      );
      await app.addClaudeProvider(
        claudeProvider("pal-b", "Palette Bravo", "http://127.0.0.1:9/bravo"),
      );
      await app.invoke("switch_provider", { app: "claude", id: "pal-a" });
      await app.reload();
      assert.equal(liveBaseUrl(app), "http://127.0.0.1:9/alpha");
    });

    step("switches with Ctrl+K after previewing the change", async (app) => {
      await app.runCommand(
        t("palette.switchProvider", { name: "Palette Bravo" }),
      );
      await app.find(
        `//*[normalize-space(.)=${lit(t("switchPreview.title", { name: "Palette Bravo" }))}]`,
        "switch preview dialog",
      );
      // The diff names the new base URL before anything is written.
      await app.waitFor("the preview diff", async () =>
        (await app.pageText()).includes("127.0.0.1:9/bravo"),
      );
      assert.equal(liveBaseUrl(app), "http://127.0.0.1:9/alpha");
      await app.click(
        await app.find(
          `//*[@role='dialog' or @role='alertdialog']//button[normalize-space(.)=${lit(t("switchPreview.confirm"))}]`,
          "confirm switch",
        ),
      );
      await app.waitFor(
        "Palette Bravo current",
        async () => (await app.currentProvider()) === "pal-b",
      );
      assert.equal(liveBaseUrl(app), "http://127.0.0.1:9/bravo");
    });

    step("undoes the switch from the history", async (app) => {
      await app.runCommand(
        t("palette.openSetting", { name: t("settings.lifecycle.history") }),
      );
      const summary = t("switchHistory.switchSummary", {
        from: "Palette Alpha",
        to: "Palette Bravo",
      });
      const undo = await app.find(
        `(//li[.//*[contains(normalize-space(.), ${lit(summary)})]]//button[normalize-space(.)=${lit(t("switchHistory.revertBefore"))}])[1]`,
        "undo button of the switch",
      );
      await app.click(undo);
      await app.click(
        await app.find(byText("button", t("switchHistory.confirm")), "restore"),
      );
      await app.waitFor(
        "Palette Alpha current again",
        async () => (await app.currentProvider()) === "pal-a",
      );
      assert.equal(liveBaseUrl(app), "http://127.0.0.1:9/alpha");
      const history = await app.invoke("list_switch_history", {
        app: "claude",
      });
      assert.equal(history[0].kind, "revert", JSON.stringify(history[0]));
      await app.waitFor("the revert in the timeline", async () =>
        (await app.pageText()).includes(
          t("switchHistory.revertSummary", {
            from: "Palette Bravo",
            to: "Palette Alpha",
          }),
        ),
      );
    });
  },
);
