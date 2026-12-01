// E2E UI smoke suite (CCS-314, CCS-808).
//
// Run: `xvfb-run -a pnpm test:e2e` (CI: .github/workflows/e2e.yml). Every
// `e2e/*.test.mjs` file is one or more test groups; each group runs against
// its own throw-away home and app session (e2e/lib/app.mjs, CCS-1408).
//
// Prerequisites:
//   - a built app binary with bundled frontend
//       pnpm build:renderer
//       cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
//   - tauri-driver (`cargo install tauri-driver --locked`)
//   - Linux: WebKitWebDriver (`apt install webkit2gtk-driver`) and a display
//     (`xvfb-run`).
//
// Environment (see also e2e/lib/app.mjs):
//   E2E_MAX_FIRST_PAINT_MS  cold-start budget (launch -> first contentful
//                      paint); CI sets 30000 / 45000 on Windows (CCS-529,
//                      see e2e.yml); only reported when unset
//
// This file covers first run, the cold-start time, add / edit / switch /
// delete provider, routing toggle, MCP add, a settings round trip, export /
// import, the session manager and dark-mode contrast with screenshots.

import { after } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { appGroup, ARTIFACTS, t, TIMEOUT } from "./lib/app.mjs";
import { contrastReport } from "./lib/contrast.mjs";
import { byText, cardButton, containsText, lit } from "./lib/util.mjs";

const MAX_FIRST_PAINT_MS = process.env.E2E_MAX_FIRST_PAINT_MS
  ? Number(process.env.E2E_MAX_FIRST_PAINT_MS)
  : null;
const metrics = {};

function writeMetrics() {
  fs.mkdirSync(ARTIFACTS, { recursive: true });
  fs.writeFileSync(
    path.join(ARTIFACTS, "metrics.json"),
    JSON.stringify(metrics, null, 2),
  );
  const rows = Object.entries(metrics)
    .map(
      ([k, v]) => `| ${k} | ${typeof v === "object" ? JSON.stringify(v) : v} |`,
    )
    .join("\n");
  console.log(`e2e metrics:\n${JSON.stringify(metrics, null, 2)}`);
  if (process.env.GITHUB_STEP_SUMMARY) {
    fs.appendFileSync(
      process.env.GITHUB_STEP_SUMMARY,
      `### E2E metrics (${process.platform})\n\n| Metric | Value |\n| --- | --- |\n${rows}\n\n`,
    );
  }
}

after(writeMetrics);

const settingsFile = (app) =>
  path.join(app.home, ".cc-switch", "settings.json");
const readSettings = (app) =>
  JSON.parse(fs.readFileSync(settingsFile(app), "utf8"));

async function openSettings(app) {
  await app.click(
    await app.find(`//button[@title=${lit(t("common.settings"))}]`, "settings"),
  );
  await app.find(
    `//h1[normalize-space(.)=${lit(t("settings.title"))}]`,
    "settings page",
  );
}

async function clickSwitch(app, label) {
  const sw = await app.find(
    `//button[@role='switch' and @aria-label=${lit(label)}]`,
    `${label} switch`,
  );
  const before = await app.attribute(sw, "aria-checked");
  await app.click(sw);
  await app.waitFor(
    `${label} toggled`,
    async () => (await app.attribute(sw, "aria-checked")) !== before,
  );
  return before !== "true";
}

// enableLocalProxy shows the routing toggle in the header.
appGroup("core flows", { settings: { enableLocalProxy: true } }, (step) => {
  step(
    "first run shows the welcome notice and the main window",
    async (app) => {
      metrics.sessionReadyMs = app.sessionReadyMs;
      // First contentful paint in wall-clock time (performance.timeOrigin is
      // epoch-based); falls back to the first time React rendered into #root.
      const paint = await app.waitFor(
        "first paint",
        () =>
          app.exec(
            "const p = performance.getEntriesByName('first-contentful-paint')[0];" +
              "const root = document.getElementById('root');" +
              "if (p) return { at: performance.timeOrigin + p.startTime, source: 'first-contentful-paint' };" +
              "if (root && root.childElementCount > 0) return { at: Date.now(), source: 'root-rendered' };" +
              "return null;",
          ),
        Math.max(TIMEOUT, 90000),
      );
      metrics.firstPaintMs = Math.round(paint.at - app.launchedAt);
      metrics.firstPaintSource = paint.source;
      // Start-up (DB creation, live config import) can take a while on CI.
      await app.find(
        containsText("*", t("firstRunNotice.title")),
        "welcome notice",
        Math.max(TIMEOUT, 90000),
      );
      metrics.firstScreenMs = Date.now() - app.launchedAt;
      await app.click(
        await app.find(byText("button", t("firstRunNotice.confirm"))),
      );
      await app.find(
        `//button[@aria-label=${lit(t("common.add"))}]`,
        "add button",
      );
    },
  );

  step("records the cold-start time to first paint", () => {
    assert.ok(
      Number.isFinite(metrics.firstPaintMs) && metrics.firstPaintMs > 0,
      `first paint not measured: ${JSON.stringify(metrics)}`,
    );
    if (MAX_FIRST_PAINT_MS !== null) {
      assert.ok(
        metrics.firstPaintMs <= MAX_FIRST_PAINT_MS,
        `cold start to first paint ${metrics.firstPaintMs} ms > budget ${MAX_FIRST_PAINT_MS} ms`,
      );
    }
  });

  step("adds a provider from a preset", async (app) => {
    await app.click(
      await app.find(`//button[@aria-label=${lit(t("common.add"))}]`),
    );
    await app.find(
      containsText("*", t("providerPreset.label")),
      "add provider panel",
    );
    // One-time "About Common Config" notice on first add.
    const notice = await app
      .find(
        containsText("*", t("confirm.commonConfig.title")),
        "common config notice",
        5000,
      )
      .catch(() => null);
    if (notice) {
      await app.click(
        await app.find(
          byText("button", t("confirm.commonConfig.confirm")),
          "notice confirm",
        ),
      );
    }
    // Any vendor preset works; DeepSeek ships in every build.
    const presets = await app.waitFor("DeepSeek preset", async () => {
      const found = await app.findAll(
        "//button[contains(normalize-space(.), 'DeepSeek')]",
      );
      return found.length ? found : null;
    });
    await app.exec("arguments[0].scrollIntoView({block: 'center'})", [
      { "element-6066-11e4-a52e-4f735466cecf": presets[0] },
    ]);
    await app.click(presets[0]);
    const keyInput = await app.find(
      "//*[normalize-space(text())='API Key']/following::input[1]",
      "API key input",
    );
    await app.type(keyInput, "sk-e2e-smoke-test-key");
    // The footer submit button (text "Add"; the header one is icon-only).
    const submits = await app.findAll(byText("button", t("common.add")));
    assert.ok(submits.length > 0, "submit button");
    await app.click(submits[submits.length - 1]);
    await app.waitFor("provider card", async () => {
      const text = await app.pageText();
      return (
        text.includes("DeepSeek") && !text.includes(t("providerPreset.label"))
      );
    });
  });

  step("edits a provider", async (app) => {
    await app.click(
      await app.findAny(
        cardButton("DeepSeek", t("common.edit")),
        "DeepSeek edit button",
      ),
    );
    const name = await app.find(
      `//*[normalize-space(text())=${lit(t("provider.name"))}]/following::input[1]`,
      "provider name input",
    );
    // Select all + delete: WebDriver clear() bypasses React onChange.
    await app.replaceText(name, "DeepSeek E2E");
    const saves = await app.findAll(byText("button", t("common.save")));
    assert.ok(saves.length > 0, "save button");
    await app.click(saves[saves.length - 1]);
    await app.waitFor("renamed provider card", async () => {
      const text = await app.pageText();
      return (
        text.includes("DeepSeek E2E") &&
        !text.includes("DeepSeekDeepSeek") &&
        !text.includes(t("provider.name"))
      );
    });
  });

  step("switches providers", async (app) => {
    // The first added provider becomes current; switch to the other one
    // (the built-in official entry) via its Enable button, which only fades
    // in on hover.
    await app.click(
      await app.findAny(
        `//button[normalize-space(.)=${lit(t("provider.enable"))}]`,
        "enable button",
      ),
    );
    await app.waitFor("official provider in use", async () => {
      const text = await app.pageText();
      const inUse = text.indexOf(t("provider.inUse"));
      return inUse !== -1 && inUse < text.indexOf("DeepSeek");
    });
  });

  step("starts the local routing service", async (app) => {
    const toggle = await app.find("//button[@role='switch']", "proxy toggle");
    await app.click(toggle);
    await app.waitFor(
      "routing toggle on",
      async () => (await app.attribute(toggle, "aria-checked")) === "true",
    );
  });

  step("adds an MCP server", async (app) => {
    await app.click(
      await app.find(`//button[@title=${lit(t("mcp.title"))}]`, "MCP button"),
    );
    await app.find(
      `//h1[normalize-space(.)=${lit(t("mcp.unifiedPanel.title"))}]`,
      "MCP panel",
    );
    // The panel is lazy-loaded; until it has mounted, the header button has
    // no panel to open, so click again on every poll until the form shows.
    const idInput = `//input[@placeholder=${lit(t("mcp.form.titlePlaceholder"))}]`;
    await app.waitFor("MCP form", async () => {
      if ((await app.findAll(idInput)).length) return true;
      const add = await app.findAll(byText("button", t("mcp.addMcp")));
      if (add[0]) await app.click(add[0]);
      return false;
    });
    const id = await app.find(idInput, "MCP id input");
    await app.type(id, "e2e-echo");
    // CodeMirror auto-closes brackets and quotes and types over them, so
    // typing the JSON character by character yields exactly this text.
    const editor = await app.find(
      "//*[contains(@class,'cm-content')]",
      "editor",
    );
    await app.click(editor);
    await app.type(editor, '{"type":"stdio","command":"echo"}');
    const adds = await app.findAll(byText("button", t("common.add")));
    assert.ok(adds.length > 0, "MCP submit button");
    await app.click(adds[adds.length - 1]);
    await app.waitFor("MCP server listed", async () => {
      const text = await app.pageText();
      return (
        text.includes("e2e-echo") &&
        !text.includes(t("mcp.form.titlePlaceholder"))
      );
    });
    const stored = await app.invoke("get_mcp_servers").catch(() => null);
    if (stored) assert.ok(JSON.stringify(stored).includes("e2e-echo"));
    await app.goBack();
  });

  step("round-trips a setting through settings.json", async (app) => {
    await openSettings(app);
    const label = t("settings.minimizeToTray");
    const before = readSettings(app).minimizeToTrayOnClose ?? true;
    const now = await clickSwitch(app, label);
    assert.equal(now, !before);
    // Saved immediately or via the Save button, depending on the tab.
    const saves = await app.findAll(byText("button", t("common.save")));
    for (const id of saves) if (await app.displayed(id)) await app.click(id);
    await app.waitFor(
      "settings.json updated",
      async () => readSettings(app).minimizeToTrayOnClose === now,
    );
    await app.goBack();
    await openSettings(app);
    const sw = await app.find(
      `//button[@role='switch' and @aria-label=${lit(label)}]`,
      "switch after reopen",
    );
    assert.equal(await app.attribute(sw, "aria-checked"), String(now));
    await app.goBack();
  });

  step(
    "exports, deletes a provider and restores it by importing",
    async (app) => {
      const file = path.join(app.home, "e2e-export.sql");
      await app.invoke("export_config_to_file", { filePath: file });
      assert.ok(fs.existsSync(file), "export file written");
      assert.ok(
        fs.readFileSync(file, "utf8").includes("DeepSeek E2E"),
        "export contains the provider",
      );

      await app.click(
        await app.findAny(
          cardButton("DeepSeek", t("common.delete")),
          "DeepSeek delete button",
        ),
      );
      await app.find(
        containsText("*", t("confirm.deleteProvider")),
        "delete confirmation",
      );
      await app.click(await app.find(byText("button", t("common.confirm"))));
      await app.waitFor(
        "provider deleted",
        async () => !(await app.pageText()).includes("DeepSeek E2E"),
      );

      await app.invoke("import_config_from_file", { filePath: file });
      await app.exec("location.reload()");
      await app.waitFor("provider restored by import", async () =>
        (await app.pageText()).includes("DeepSeek E2E"),
      );
    },
  );

  // CCS-1404: the mini switcher's global hotkey really registers with the
  // OS (X11 under xvfb), is persisted, and is released again. Global
  // shortcuts are machine-wide, so this runs only where asked
  // (CC_SWITCH_E2E_HOTKEY=1, the nightly hotkey job).
  step(
    "registers and releases the mini switcher hotkey",
    async (app) => {
      const hotkey = "CmdOrCtrl+Alt+Shift+F12";
      const saved = await app.invoke("set_mini_switcher_hotkey", { hotkey });
      assert.equal(saved, hotkey);
      await app.waitFor(
        "hotkey saved to settings.json",
        async () => readSettings(app).miniSwitcherHotkey === hotkey,
      );
      // Registering the same accelerator again is a no-op, not a conflict.
      assert.equal(
        await app.invoke("set_mini_switcher_hotkey", { hotkey }),
        hotkey,
      );
      assert.equal(
        await app.invoke("set_mini_switcher_hotkey", { hotkey: null }),
        null,
      );
      await app.waitFor(
        "hotkey cleared",
        async () => !readSettings(app).miniSwitcherHotkey,
      );
    },
    { skip: process.env.CC_SWITCH_E2E_HOTKEY !== "1" },
  );

  step("opens the session manager", async (app) => {
    await app.click(
      await app.find(
        `//*[@title=${lit(t("sessionManager.title"))}]`,
        "sessions button",
      ),
    );
    await app.waitFor("session manager", async () => {
      const text = await app.pageText();
      return (
        text.includes(t("sessionManager.title")) ||
        text.includes(t("sessionManager.noSessions"))
      );
    });
  });

  step("renders dark mode with readable text contrast", async (app) => {
    await app.goBack();
    await app.screenshot("light-providers");
    await openSettings(app);
    await app.click(
      await app.find(byText("button", t("settings.themeDark")), "dark theme"),
    );
    await app.waitFor("dark class on <html>", () =>
      app.exec("return document.documentElement.classList.contains('dark')"),
    );
    // Sample colours once the theme transitions have finished.
    await app.settled("theme transitions");
    await app.screenshot("dark-settings");
    const settingsReport = await contrastReport(
      app,
      "dark-settings",
      ARTIFACTS,
    );
    await app.goBack();
    await app.settled("view transitions");
    await app.screenshot("dark-providers");
    const providersReport = await contrastReport(
      app,
      "dark-providers",
      ARTIFACTS,
    );

    metrics.darkContrast = {
      checked: settingsReport.checked + providersReport.checked,
      belowAA: settingsReport.belowAA.length + providersReport.belowAA.length,
      below3: settingsReport.failing.length + providersReport.failing.length,
    };
    assert.ok(providersReport.checked > 3, "contrast check saw the page");
    const failing = [...settingsReport.failing, ...providersReport.failing];
    assert.deepEqual(
      failing,
      [],
      `dark-mode text below 3:1 contrast (see ${ARTIFACTS}):\n` +
        failing.map((f) => `  ${f.ratio}:1 "${f.text}"`).join("\n"),
    );
  });
});
