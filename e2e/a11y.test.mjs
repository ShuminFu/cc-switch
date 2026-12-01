// axe inside the real WebView (CCS-1407). The jsdom suites run axe with
// `color-contrast` disabled (jsdom has no layout or computed colours); here
// every rule runs, contrast included, on the main views in light and dark
// mode and on an open dialog. Each report is written to
// e2e-artifacts/axe-<view>.json.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { appGroup, ARTIFACTS, ROOT, t } from "./lib/app.mjs";
import { byText, lit, summarizeAxe } from "./lib/util.mjs";

const AXE_SOURCE = fs.readFileSync(
  path.join(ROOT, "node_modules", "axe-core", "axe.min.js"),
  "utf8",
);

/** Runs axe on the page and returns the serious and critical violations. */
async function axe(app, view) {
  const loaded = await app.exec(
    "return typeof window.axe !== 'undefined' && typeof window.axe.run === 'function'",
  );
  if (!loaded) {
    await app.exec(`${AXE_SOURCE}\nreturn true;`);
  }
  const results = await app.execAsync(
    "window.axe.run(document, { resultTypes: ['violations'] })" +
      ".then((r) => done({ violations: r.violations.map((v) => ({ id: v.id, impact: v.impact, help: v.help, nodes: v.nodes.map((n) => ({ target: n.target, summary: n.failureSummary })) })) }))" +
      ".catch((e) => done({ error: String(e) }));",
  );
  assert.equal(results.error, undefined, results.error);
  fs.mkdirSync(ARTIFACTS, { recursive: true });
  fs.writeFileSync(
    path.join(ARTIFACTS, `axe-${view}.json`),
    JSON.stringify(results, null, 2),
  );
  return summarizeAxe(results, { minImpact: "serious" });
}

function assertClean(view, violations) {
  assert.deepEqual(
    violations,
    [],
    `axe (${view}) serious or critical violations:\n` +
      violations
        .map(
          (v) =>
            `  ${v.impact} ${v.id}: ${v.help}\n    ${v.targets.slice(0, 5).join("\n    ")}`,
        )
        .join("\n"),
  );
}

appGroup("axe in the WebView", {}, (step) => {
  step("main view (light)", async (app) => {
    await app.dismissFirstRun();
    await app.settled();
    assertClean("providers-light", await axe(app, "providers-light"));
  });

  step("settings (light)", async (app) => {
    await app.click(
      await app.find(
        `//button[@title=${lit(t("common.settings"))}]`,
        "settings",
      ),
    );
    await app.find(
      `//h1[normalize-space(.)=${lit(t("settings.title"))}]`,
      "settings page",
    );
    await app.settled();
    assertClean("settings-light", await axe(app, "settings-light"));
  });

  step("command palette (dark)", async (app) => {
    await app.click(
      await app.find(byText("button", t("settings.themeDark")), "dark theme"),
    );
    await app.waitFor("dark class on <html>", () =>
      app.exec("return document.documentElement.classList.contains('dark')"),
    );
    await app.goBack();
    await app.openPalette();
    await app.settled();
    assertClean("palette-dark", await axe(app, "palette-dark"));
    await app.keys("\uE00C");
  });

  step("main view (dark)", async (app) => {
    await app.waitFor(
      "palette closed",
      async () =>
        (
          await app.findAll(
            `//input[@placeholder=${lit(t("palette.placeholder"))}]`,
          )
        ).length === 0,
    );
    await app.settled();
    assertClean("providers-dark", await axe(app, "providers-dark"));
  });
});
