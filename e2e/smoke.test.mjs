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
//
// The app runs against a throw-away HOME, so it never touches real configs.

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

// ─── lifecycle ───────────────────────────────────────────────

let driver;
let home;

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
  const env = {
    ...process.env,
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
  const session = await wd("POST", "/session", {
    capabilities: {
      alwaysMatch: {
        browserName: "wry",
        "tauri:options": { application: APP },
      },
    },
  });
  sessionId = session.sessionId;
});

after(async () => {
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
    await click(await find(byText("button", t("firstRunNotice.confirm"))));
    await find(`//button[@aria-label=${lit(t("common.add"))}]`, "add button");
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
});
