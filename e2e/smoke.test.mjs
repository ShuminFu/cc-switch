// E2E UI smoke suite (CCS-314).
//
// Drives the real desktop app through tauri-driver (W3C WebDriver) with a
// tiny dependency-free client, so it runs with plain `node --test`.
//
// Run: `xvfb-run -a pnpm test:e2e` (CI: .github/workflows/e2e.yml).
//
// Prerequisites:
//   - a built app binary with bundled frontend
//       pnpm build:renderer
//       cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
//   - tauri-driver (`cargo install tauri-driver --locked`)
//   - Linux: WebKitWebDriver (`apt install webkit2gtk-driver`) and a display
//     (`xvfb-run`).
//
// Environment:
//   CC_SWITCH_E2E_APP  path to the app binary (default: src-tauri/target/debug/cc-switch)
//   TAURI_DRIVER       path to tauri-driver (default: tauri-driver on PATH)
//   E2E_TIMEOUT_MS     per-step timeout (default 30000)
//   E2E_NATIVE_DRIVER  Windows: path to msedgedriver.exe
//   E2E_ARTIFACTS_DIR  screenshots + metrics.json (default: e2e-artifacts)
//   E2E_MAX_FIRST_PAINT_MS  cold-start budget (launch -> first contentful
//                      paint); CI sets 30000 / 45000 on Windows (CCS-529,
//                      see e2e.yml); only reported when unset
//
// The app runs against a throw-away HOME, so it never touches real configs.
//
// Besides the smoke flows (CCS-314) the suite covers edit / delete provider,
// MCP add, a settings round trip, export / import (CCS-808), records the
// cold-start time to first paint, and checks text contrast in dark mode
// with screenshots of both themes.

import { after, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const APP =
  process.env.CC_SWITCH_E2E_APP ??
  path.join(
    ROOT,
    "src-tauri",
    "target",
    "debug",
    process.platform === "win32" ? "cc-switch.exe" : "cc-switch",
  );
const DRIVER = process.env.TAURI_DRIVER ?? "tauri-driver";
const PORT = Number(process.env.E2E_DRIVER_PORT ?? 4444);
const TIMEOUT = Number(process.env.E2E_TIMEOUT_MS ?? 30000);
const en = JSON.parse(
  fs.readFileSync(path.join(ROOT, "src/i18n/locales/en.json"), "utf8"),
);
const t = (key) =>
  key.split(".").reduce((acc, part) => (acc ? acc[part] : undefined), en);
const ARTIFACTS = path.resolve(
  ROOT,
  process.env.E2E_ARTIFACTS_DIR ?? "e2e-artifacts",
);
const MAX_FIRST_PAINT_MS = process.env.E2E_MAX_FIRST_PAINT_MS
  ? Number(process.env.E2E_MAX_FIRST_PAINT_MS)
  : null;
const metrics = {};

// ─── minimal WebDriver client ────────────────────────────────

const base = `http://127.0.0.1:${PORT}`;
let sessionId;

async function wd(method, url, body) {
  const res = await fetch(`${base}${url}`, {
    method,
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await res.json().catch(() => ({}));
  if (!res.ok) {
    const err = new Error(
      `${method} ${url} -> ${res.status}: ${JSON.stringify(json.value ?? json)}`,
    );
    err.status = res.status;
    throw err;
  }
  return json.value;
}

const s = (suffix) => `/session/${sessionId}${suffix}`;
const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";

async function waitFor(what, fn, timeout = TIMEOUT) {
  const deadline = Date.now() + timeout;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const value = await fn();
      if (value) return value;
    } catch (e) {
      lastError = e;
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  let snapshot = "";
  try {
    snapshot = await wd("POST", s("/execute/sync"), {
      script:
        "const btns = [...document.querySelectorAll('button')].slice(0, 60).map((b) => { const r = b.getBoundingClientRect(); const cs = getComputedStyle(b); return `${b.getAttribute('aria-label') || b.title || b.innerText.trim().slice(0, 20)} @${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.width)}x${Math.round(r.height)} vis=${cs.visibility} op=${cs.opacity} disp=${cs.display}`; }).join('\\n'); return location.href + ` [${innerWidth}x${innerHeight} dpr=${devicePixelRatio}]` + '\\n' + (document.body ? document.body.innerText.slice(0, 1500) : '<no body>') + '\\n--- buttons ---\\n' + btns",
      args: [],
    });
  } catch (e) {
    snapshot = `<snapshot failed: ${e.message}>`;
  }
  throw new Error(
    `Timed out waiting for ${what}${lastError ? `: ${lastError.message}` : ""}\n--- page ---\n${snapshot}`,
  );
}

async function findAll(xpath) {
  const found = await wd("POST", s("/elements"), {
    using: "xpath",
    value: xpath,
  });
  return found.map((e) => e[ELEMENT]);
}

async function displayed(id) {
  return wd("GET", s(`/element/${id}/displayed`)).catch(() => false);
}

/** First displayed element matching `xpath`. */
async function find(xpath, what = xpath, timeout) {
  return waitFor(
    what,
    async () => {
      for (const id of await findAll(xpath)) {
        if (await displayed(id)) return id;
      }
      return null;
    },
    timeout,
  );
}

// Dialog animations and fixed banners (update notice, env-conflict banner)
// can make WebKit report "click intercepted" (and hover-only buttons "not
// interactable"); fall back to a DOM click on
// the same element, which still exercises the real React handlers.
const click = async (id) => {
  try {
    await wd("POST", s(`/element/${id}/click`), {});
  } catch (e) {
    const msg = String(e.message);
    if (!msg.includes("click intercepted") && !msg.includes("not interactable"))
      throw e;
    await wd("POST", s("/execute/sync"), {
      script:
        "arguments[0].scrollIntoView({block: 'center'}); arguments[0].click();",
      args: [{ [ELEMENT]: id }],
    });
  }
};
const type = (id, text) => wd("POST", s(`/element/${id}/value`), { text });
const pageText = () =>
  wd("POST", s("/execute/sync"), {
    script: "return document.body.innerText",
    args: [],
  });

const lit = (text) =>
  text.includes("'")
    ? `concat('${text.split("'").join(`',"'",'`)}')`
    : `'${text}'`;
const byText = (tag, text) => `//${tag}[normalize-space(.)=${lit(text)}]`;
// Elements whose *own* text contains `text` (not every ancestor).
const containsText = (tag, text) =>
  `//${tag}[text()[contains(., ${lit(text)})]]`;
// Smallest element containing `text` that also holds a button titled
// `title`, e.g. the provider card of "DeepSeek" and its "Edit" button.
const cardButton = (text, title) => {
  const card = `*[contains(normalize-space(.), ${lit(text)}) and .//button[@title=${lit(title)}]]`;
  return `//${card}[not(.//${card})]//button[@title=${lit(title)}]`;
};

const exec = (script, args = []) =>
  wd("POST", s("/execute/sync"), { script, args });
// Runs `script` with a `done(value)` callback (W3C execute/async).
const execAsync = (script, args = []) =>
  wd("POST", s("/execute/async"), {
    script: `const done = arguments[arguments.length - 1]; ${script}`,
    args,
  });
/** Calls a backend command through the app's own IPC bridge. */
async function invoke(command, args = {}) {
  const result = await execAsync(
    "window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1])" +
      ".then((value) => done({ ok: true, value }))" +
      ".catch((error) => done({ ok: false, error: String(error) }));",
    [command, args],
  );
  if (!result.ok) throw new Error(`${command} failed: ${result.error}`);
  return result.value;
}

async function screenshot(name) {
  const png = await wd("GET", s("/screenshot"));
  fs.mkdirSync(ARTIFACTS, { recursive: true });
  const file = path.join(ARTIFACTS, `${name}.png`);
  fs.writeFileSync(file, Buffer.from(png, "base64"));
  return file;
}

async function clickSwitch(label) {
  const sw = await find(
    `//button[@role='switch' and @aria-label=${lit(label)}]`,
    `${label} switch`,
  );
  const before = await wd("GET", s(`/element/${sw}/attribute/aria-checked`));
  await click(sw);
  await waitFor(`${label} toggled`, async () => {
    const now = await wd("GET", s(`/element/${sw}/attribute/aria-checked`));
    return now !== before;
  });
  return before !== "true";
}

const settingsFile = () => path.join(home, ".cc-switch", "settings.json");
const readSettings = () => JSON.parse(fs.readFileSync(settingsFile(), "utf8"));

async function openSettings() {
  await click(
    await find(`//button[@title=${lit(t("common.settings"))}]`, "settings"),
  );
  await find(
    `//h1[normalize-space(.)=${lit(t("settings.title"))}]`,
    "settings page",
  );
}

async function goBack() {
  await click(
    await find(`//button[@aria-label=${lit(t("common.back"))}]`, "back"),
  );
  await find(`//button[@aria-label=${lit(t("common.add"))}]`, "main view");
}

/**
 * WCAG contrast of every visible text node against its effective
 * background (alpha-composited ancestor backgrounds, element opacity).
 * Returns the failing samples, worst first.
 */
const CONTRAST_SCRIPT = String.raw`
  const parse = (c) => {
    const m = /rgba?\(([^)]+)\)/.exec(c || "");
    if (!m) return null;
    const p = m[1].split(/[\s,\/]+/).filter(Boolean).map(Number);
    return { r: p[0], g: p[1], b: p[2], a: p.length > 3 ? p[3] : 1 };
  };
  const over = (top, bottom) => {
    const a = top.a + bottom.a * (1 - top.a);
    if (a === 0) return { r: 0, g: 0, b: 0, a: 0 };
    const mix = (k) => (top[k] * top.a + bottom[k] * bottom.a * (1 - top.a)) / a;
    return { r: mix("r"), g: mix("g"), b: mix("b"), a };
  };
  const lum = ({ r, g, b }) => {
    const ch = (v) => {
      v /= 255;
      return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    };
    return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b);
  };
  const pageBg =
    parse(getComputedStyle(document.body).backgroundColor) ||
    { r: 255, g: 255, b: 255, a: 1 };
  const background = (el) => {
    const layers = [];
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      const c = parse(getComputedStyle(n).backgroundColor);
      if (c && c.a > 0) {
        layers.push(c);
        if (c.a >= 1) break;
      }
    }
    let bg = pageBg.a >= 1 ? pageBg : over(pageBg, { r: 255, g: 255, b: 255, a: 1 });
    for (let i = layers.length - 1; i >= 0; i--) bg = over(layers[i], bg);
    return bg;
  };
  const opacity = (el) => {
    let o = 1;
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      o *= Number(getComputedStyle(n).opacity || 1);
    }
    return o;
  };
  const results = [];
  const seen = new Set();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const el = node.parentElement;
    if (!el || seen.has(el) || !node.textContent.trim()) continue;
    seen.add(el);
    if (el.closest("[aria-hidden='true'], [disabled], .sr-only, script, style")) continue;
    const cs = getComputedStyle(el);
    const rect = el.getBoundingClientRect();
    if (cs.visibility !== "visible" || rect.width < 1 || rect.height < 1) continue;
    if (rect.bottom < 0 || rect.top > innerHeight || rect.right < 0 || rect.left > innerWidth) continue;
    const op = opacity(el);
    if (op < 0.1) continue;
    const fg0 = parse(cs.color);
    if (!fg0) continue;
    const bg = background(el);
    const fg = over({ ...fg0, a: fg0.a * op }, bg);
    const l1 = lum(fg);
    const l2 = lum(bg);
    const ratio = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
    const size = parseFloat(cs.fontSize);
    const large = size >= 24 || (size >= 18.66 && Number(cs.fontWeight) >= 700);
    results.push({
      text: node.textContent.trim().slice(0, 40),
      ratio: Math.round(ratio * 100) / 100,
      large,
      color: cs.color,
      background: "rgb(" + [bg.r, bg.g, bg.b].map(Math.round).join(", ") + ")",
    });
  }
  return results;
`;

async function contrastReport(name) {
  const samples = await exec(CONTRAST_SCRIPT);
  // WCAG AA: 4.5:1 for text, 3:1 for large text. Hard floor 3:1 for all.
  const belowAA = samples
    .filter((x) => x.ratio < (x.large ? 3 : 4.5))
    .sort((a, b) => a.ratio - b.ratio);
  const failing = samples.filter((x) => x.ratio < 3);
  fs.mkdirSync(ARTIFACTS, { recursive: true });
  fs.writeFileSync(
    path.join(ARTIFACTS, `${name}-contrast.json`),
    JSON.stringify({ checked: samples.length, belowAA }, null, 2),
  );
  return { checked: samples.length, belowAA, failing };
}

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

// ─── lifecycle ───────────────────────────────────────────────

let driver;
let home;
let launchedAt;

before(async () => {
  assert.ok(
    fs.existsSync(APP),
    `App binary not found at ${APP}; build it first (see the header of this file)`,
  );
  home = fs.mkdtempSync(path.join(os.tmpdir(), "cc-switch-e2e-"));
  // Force the English UI so selectors can use en.json strings.
  fs.mkdirSync(path.join(home, ".cc-switch"), { recursive: true });
  fs.writeFileSync(
    path.join(home, ".cc-switch", "settings.json"),
    // enableLocalProxy shows the routing toggle in the header.
    JSON.stringify({ language: "en", enableLocalProxy: true }),
  );
  // Provider variables of the host (ANTHROPIC_*, OPENAI_*, GEMINI_*) would
  // raise the env-conflict banner, which covers the header actions.
  const hostEnv = Object.fromEntries(
    Object.entries(process.env).filter(
      ([name]) => !/ANTHROPIC|OPENAI|GEMINI/i.test(name),
    ),
  );
  const env = {
    ...hostEnv,
    HOME: home,
    USERPROFILE: home,
    CC_SWITCH_TEST_HOME: home,
    XDG_CONFIG_HOME: path.join(home, ".config"),
    XDG_DATA_HOME: path.join(home, ".local/share"),
    LANG: "en_US.UTF-8",
    LANGUAGE: "en",
    CC_SWITCH_DISABLE_KEYCHAIN: "1",
  };
  // Windows: tauri-driver needs the Edge WebDriver path (E2E_NATIVE_DRIVER).
  const driverArgs = ["--port", String(PORT)];
  if (process.env.E2E_NATIVE_DRIVER) {
    driverArgs.push("--native-driver", process.env.E2E_NATIVE_DRIVER);
  }
  driver = spawn(DRIVER, driverArgs, {
    env,
    stdio: ["ignore", "inherit", "inherit"],
  });
  await waitFor(
    "tauri-driver",
    () => wd("GET", "/status").then(() => true),
    20000,
  );
  // Cold start: the session request launches the app process.
  launchedAt = Date.now();
  const session = await wd("POST", "/session", {
    capabilities: {
      alwaysMatch: {
        browserName: "wry",
        "tauri:options": { application: APP },
      },
    },
  });
  sessionId = session.sessionId;
  metrics.sessionReadyMs = Date.now() - launchedAt;
  // First contentful paint in wall-clock time (performance.timeOrigin is
  // epoch-based); falls back to the first time React rendered into #root.
  const paint = await waitFor(
    "first paint",
    () =>
      exec(
        "const p = performance.getEntriesByName('first-contentful-paint')[0];" +
          "const root = document.getElementById('root');" +
          "if (p) return { at: performance.timeOrigin + p.startTime, source: 'first-contentful-paint' };" +
          "if (root && root.childElementCount > 0) return { at: Date.now(), source: 'root-rendered' };" +
          "return null;",
      ),
    Math.max(TIMEOUT, 90000),
  );
  metrics.firstPaintMs = Math.round(paint.at - launchedAt);
  metrics.firstPaintSource = paint.source;
});

after(async () => {
  writeMetrics();
  if (sessionId) await wd("DELETE", s("")).catch(() => {});
  driver?.kill();
  if (home) fs.rmSync(home, { recursive: true, force: true });
});

// ─── smoke steps (run in order, share one app instance) ──────

describe("cc-switch smoke", () => {
  it("first run shows the welcome notice and the main window", async () => {
    // Start-up (DB creation, live config import) can take a while on CI.
    await find(
      containsText("*", t("firstRunNotice.title")),
      "welcome notice",
      Math.max(TIMEOUT, 90000),
    );
    metrics.firstScreenMs = Date.now() - launchedAt;
    await click(await find(byText("button", t("firstRunNotice.confirm"))));
    await find(`//button[@aria-label=${lit(t("common.add"))}]`, "add button");
  });

  it("records the cold-start time to first paint", () => {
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

  it("adds a provider from a preset", async () => {
    await click(await find(`//button[@aria-label=${lit(t("common.add"))}]`));
    await find(
      containsText("*", t("providerPreset.label")),
      "add provider panel",
    );
    // One-time "About Common Config" notice on first add.
    const notice = await find(
      containsText("*", t("confirm.commonConfig.title")),
      "common config notice",
      5000,
    ).catch(() => null);
    if (notice) {
      await click(
        await find(
          byText("button", t("confirm.commonConfig.confirm")),
          "notice confirm",
        ),
      );
    }
    // Any vendor preset works; DeepSeek ships in every build.
    const presets = await waitFor("DeepSeek preset", async () => {
      const found = await findAll(
        "//button[contains(normalize-space(.), 'DeepSeek')]",
      );
      return found.length ? found : null;
    });
    await wd("POST", s("/execute/sync"), {
      script: "arguments[0].scrollIntoView({block: 'center'})",
      args: [{ [ELEMENT]: presets[0] }],
    });
    await click(presets[0]);
    const keyInput = await find(
      "//*[normalize-space(text())='API Key']/following::input[1]",
      "API key input",
    );
    await type(keyInput, "sk-e2e-smoke-test-key");
    // The footer submit button (text "Add"; the header one is icon-only).
    const submits = await findAll(byText("button", t("common.add")));
    assert.ok(submits.length > 0, "submit button");
    await click(submits[submits.length - 1]);
    await waitFor("provider card", async () => {
      const text = await pageText();
      return (
        text.includes("DeepSeek") && !text.includes(t("providerPreset.label"))
      );
    });
  });

  it("edits a provider", async () => {
    await click(
      await waitFor("DeepSeek edit button", async () => {
        const found = await findAll(cardButton("DeepSeek", t("common.edit")));
        return found[0] ?? null;
      }),
    );
    const name = await find(
      `//*[normalize-space(text())=${lit(t("provider.name"))}]/following::input[1]`,
      "provider name input",
    );
    // Select all + delete: WebDriver clear() bypasses React onChange.
    const selectAll = process.platform === "darwin" ? "\uE03D" : "\uE009";
    await type(name, `${selectAll}a\uE000\uE003`);
    await type(name, "DeepSeek E2E");
    const saves = await findAll(byText("button", t("common.save")));
    assert.ok(saves.length > 0, "save button");
    await click(saves[saves.length - 1]);
    await waitFor("renamed provider card", async () => {
      const text = await pageText();
      return (
        text.includes("DeepSeek E2E") &&
        !text.includes("DeepSeekDeepSeek") &&
        !text.includes(t("provider.name"))
      );
    });
  });

  it("switches providers", async () => {
    // The first added provider becomes current; switch to the other one
    // (the built-in official entry) via its Enable button. The button only
    // fades in on hover, so locate it without requiring visibility.
    const enable = await waitFor("enable button", async () => {
      const found = await findAll(
        `//button[normalize-space(.)=${lit(t("provider.enable"))}]`,
      );
      return found.length ? found[0] : null;
    });
    await click(enable);
    await waitFor("official provider in use", async () => {
      const text = await pageText();
      const inUse = text.indexOf(t("provider.inUse"));
      return inUse !== -1 && inUse < text.indexOf("DeepSeek");
    });
  });

  it("starts the local routing service", async () => {
    const toggle = await find("//button[@role='switch']", "proxy toggle");
    await click(toggle);
    await waitFor("routing toggle on", async () => {
      const state = await wd(
        "GET",
        s(`/element/${toggle}/attribute/aria-checked`),
      );
      return state === "true";
    });
  });

  it("adds an MCP server", async () => {
    await click(
      await find(`//button[@title=${lit(t("mcp.title"))}]`, "MCP button"),
    );
    await find(
      `//h1[normalize-space(.)=${lit(t("mcp.unifiedPanel.title"))}]`,
      "MCP panel",
    );
    // The panel is lazy-loaded; until it has mounted, the header button
    // has no panel to open, so retry the click until the form shows.
    const idInput = `//input[@placeholder=${lit(t("mcp.form.titlePlaceholder"))}]`;
    await waitFor("MCP form", async () => {
      if ((await findAll(idInput)).length) return true;
      await click(await find(byText("button", t("mcp.addMcp")), "Add MCP"));
      await new Promise((r) => setTimeout(r, 750));
      return (await findAll(idInput)).length > 0;
    });
    const id = await find(
      `//input[@placeholder=${lit(t("mcp.form.titlePlaceholder"))}]`,
      "MCP id input",
    );
    await type(id, "e2e-echo");
    // CodeMirror auto-closes brackets and quotes and types over them, so
    // typing the JSON character by character yields exactly this text.
    const editor = await find("//*[contains(@class,'cm-content')]", "editor");
    await click(editor);
    await type(editor, '{"type":"stdio","command":"echo"}');
    const adds = await findAll(byText("button", t("common.add")));
    assert.ok(adds.length > 0, "MCP submit button");
    await click(adds[adds.length - 1]);
    await waitFor("MCP server listed", async () => {
      const text = await pageText();
      return (
        text.includes("e2e-echo") &&
        !text.includes(t("mcp.form.titlePlaceholder"))
      );
    });
    const stored = await invoke("get_mcp_servers").catch(() => null);
    if (stored) assert.ok(JSON.stringify(stored).includes("e2e-echo"));
    await goBack();
  });

  it("round-trips a setting through settings.json", async () => {
    await openSettings();
    const label = t("settings.minimizeToTray");
    const before = readSettings().minimizeToTrayOnClose ?? true;
    const now = await clickSwitch(label);
    assert.equal(now, !before);
    // Saved immediately or via the Save button, depending on the tab.
    const saves = await findAll(byText("button", t("common.save")));
    for (const id of saves) if (await displayed(id)) await click(id);
    await waitFor("settings.json updated", async () => {
      return readSettings().minimizeToTrayOnClose === now;
    });
    await goBack();
    await openSettings();
    const sw = await find(
      `//button[@role='switch' and @aria-label=${lit(label)}]`,
      "switch after reopen",
    );
    assert.equal(
      await wd("GET", s(`/element/${sw}/attribute/aria-checked`)),
      String(now),
    );
    await goBack();
  });

  it("exports, deletes a provider and restores it by importing", async () => {
    const file = path.join(home, "e2e-export.sql");
    await invoke("export_config_to_file", { filePath: file });
    assert.ok(fs.existsSync(file), "export file written");
    assert.ok(
      fs.readFileSync(file, "utf8").includes("DeepSeek E2E"),
      "export contains the provider",
    );

    await click(
      await waitFor("DeepSeek delete button", async () => {
        const found = await findAll(cardButton("DeepSeek", t("common.delete")));
        return found[0] ?? null;
      }),
    );
    await find(
      containsText("*", t("confirm.deleteProvider")),
      "delete confirmation",
    );
    await click(await find(byText("button", t("common.confirm"))));
    await waitFor("provider deleted", async () => {
      const text = await pageText();
      return !text.includes("DeepSeek E2E");
    });

    await invoke("import_config_from_file", { filePath: file });
    await exec("location.reload()");
    await waitFor("provider restored by import", async () => {
      const text = await pageText();
      return text.includes("DeepSeek E2E");
    });
  });

  // CCS-1404: the mini switcher's global hotkey really registers with the
  // OS (X11 under xvfb), is persisted, and is released again. Global
  // shortcuts are machine-wide, so this runs only where asked
  // (CC_SWITCH_E2E_HOTKEY=1, the nightly hotkey job).
  it(
    "registers and releases the mini switcher hotkey",
    { skip: process.env.CC_SWITCH_E2E_HOTKEY !== "1" },
    async () => {
      const hotkey = "CmdOrCtrl+Alt+Shift+F12";
      const saved = await invoke("set_mini_switcher_hotkey", { hotkey });
      assert.equal(saved, hotkey);
      await waitFor("hotkey saved to settings.json", async () => {
        return readSettings().miniSwitcherHotkey === hotkey;
      });
      // Registering the same accelerator again is a no-op, not a conflict.
      assert.equal(
        await invoke("set_mini_switcher_hotkey", { hotkey }),
        hotkey,
      );
      assert.equal(
        await invoke("set_mini_switcher_hotkey", { hotkey: null }),
        null,
      );
      await waitFor("hotkey cleared", async () => {
        return !readSettings().miniSwitcherHotkey;
      });
    },
  );

  it("opens the session manager", async () => {
    await click(
      await find(
        `//*[@title=${lit(t("sessionManager.title"))}]`,
        "sessions button",
      ),
    );
    await waitFor("session manager", async () => {
      const text = await pageText();
      return (
        text.includes(t("sessionManager.title")) ||
        text.includes(t("sessionManager.noSessions"))
      );
    });
  });
  it("renders dark mode with readable text contrast", async () => {
    await goBack();
    await screenshot("light-providers");
    await openSettings();
    await click(
      await find(byText("button", t("settings.themeDark")), "dark theme"),
    );
    await waitFor("dark class on <html>", () =>
      exec("return document.documentElement.classList.contains('dark')"),
    );
    // Let theme transitions finish before sampling colours.
    await new Promise((r) => setTimeout(r, 800));
    await screenshot("dark-settings");
    const settingsReport = await contrastReport("dark-settings");
    await goBack();
    await new Promise((r) => setTimeout(r, 800));
    await screenshot("dark-providers");
    const providersReport = await contrastReport("dark-providers");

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

  // Flows from CCS-808 whose features have not landed yet.
  it.todo("previews a provider switch (CCS-716)");
  it.todo("runs an action from the command palette (CCS-725)");
});
