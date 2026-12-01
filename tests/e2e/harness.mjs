// QA-11 / QA-13: shared harness for driving the built app.
//
// - an isolated HOME per run (the app and every CLI read and write there);
// - the mock upstream (tests/e2e/mock-upstream.mjs);
// - tauri-driver + a WebDriver session on the app binary;
// - step timing and screenshots written to $E2E_ARTIFACTS (default
//   e2e-artifacts/), uploaded by CI.
//
// Environment:
//   CC_SWITCH_APP     path to the built binary (default
//                     src-tauri/target/debug/cc-switch[.exe])
//   E2E_ARTIFACTS     output directory for screenshots and logs
//   TAURI_DRIVER      tauri-driver binary (default: on PATH)
//   NATIVE_DRIVER     WebKitWebDriver path, if not on PATH

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import url from "node:url";

import { startMockUpstream } from "./mock-upstream.mjs";
import { Session, startTauriDriver, waitFor } from "./webdriver.mjs";

export const root = path.resolve(
  path.dirname(url.fileURLToPath(import.meta.url)),
  "../..",
);

export function appBinary() {
  if (process.env.CC_SWITCH_APP) return path.resolve(process.env.CC_SWITCH_APP);
  const exe = process.platform === "win32" ? "cc-switch.exe" : "cc-switch";
  return path.join(root, "src-tauri", "target", "debug", exe);
}

export function artifactsDir() {
  const dir = path.resolve(
    process.env.E2E_ARTIFACTS ?? path.join(root, "e2e-artifacts"),
  );
  fs.mkdirSync(dir, { recursive: true });
  return dir;
}

// Variables from the developer's / runner's shell that would leak into the
// app or the CLIs and point them somewhere else.
const LEAKY_ENV =
  /^(ANTHROPIC_|OPENAI_|GEMINI_|GOOGLE_|CODEX_|CLAUDE_|CC_SWITCH_)/;

/** A clean environment rooted at `home`. */
export function isolatedEnv(home, extra = {}) {
  const env = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (!LEAKY_ENV.test(k)) env[k] = v;
  }
  return {
    ...env,
    HOME: home,
    USERPROFILE: home,
    XDG_CONFIG_HOME: path.join(home, ".config"),
    XDG_DATA_HOME: path.join(home, ".local", "share"),
    XDG_CACHE_HOME: path.join(home, ".cache"),
    LANG: "en_US.UTF-8",
    LC_ALL: "en_US.UTF-8",
    // CI has no keychain; the vault falls back to the database (FEAT-01).
    CC_SWITCH_DISABLE_KEYCHAIN: "1",
    // Keep traffic between the CLIs, the proxy and the mock on loopback.
    NO_PROXY: "127.0.0.1,localhost",
    no_proxy: "127.0.0.1,localhost",
    ...extra,
  };
}

/** Run named steps, timing each and screenshotting after each. */
export class Run {
  constructor(name) {
    this.name = name;
    this.dir = artifactsDir();
    this.steps = [];
    this.started = Date.now();
  }

  async step(label, fn, session) {
    const t0 = Date.now();
    process.stdout.write(`▶ ${label} … `);
    try {
      const value = await fn();
      const ms = Date.now() - t0;
      this.steps.push({ label, ok: true, ms });
      console.log(`ok (${ms} ms)`);
      if (session) await this.shot(session, label);
      return value;
    } catch (e) {
      const ms = Date.now() - t0;
      this.steps.push({ label, ok: false, ms, error: String(e?.stack ?? e) });
      console.log(`FAILED (${ms} ms)`);
      if (session) await this.shot(session, `FAILED ${label}`).catch(() => {});
      throw e;
    }
  }

  async shot(session, label) {
    const n = String(this.steps.length).padStart(2, "0");
    const file = `${this.name}-${n}-${label.replace(/[^a-z0-9]+/gi, "-").toLowerCase()}.png`;
    await session.screenshot(path.join(this.dir, file)).catch(() => {});
  }

  /** Write `<name>-report.json` and print the total. */
  finish(extra = {}) {
    const total = Date.now() - this.started;
    const report = {
      name: this.name,
      totalMs: total,
      steps: this.steps,
      ...extra,
    };
    fs.writeFileSync(
      path.join(this.dir, `${this.name}-report.json`),
      JSON.stringify(report, null, 2),
    );
    const failed = this.steps.filter((s) => !s.ok).length;
    console.log(
      `${this.name}: ${this.steps.length - failed}/${this.steps.length} steps passed in ${(total / 1000).toFixed(1)} s`,
    );
    return report;
  }
}

/**
 * Start the mock upstream, tauri-driver and the app on a fresh HOME.
 * Returns `{ home, env, mock, session, close }`.
 */
export async function launchApp(run) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-e2e-home-"));
  const env = isolatedEnv(home);
  const mock = await startMockUpstream();
  const driver = await startTauriDriver({
    env,
    logFile: path.join(run.dir, `${run.name}-tauri-driver.log`),
  });
  const app = appBinary();
  if (!fs.existsSync(app))
    throw new Error(`app binary not found: ${app} (set CC_SWITCH_APP)`);
  const session = await Session.create(driver.base, app);
  return {
    home,
    env,
    app,
    mock,
    session,
    async close() {
      await session.delete();
      driver.stop();
      await mock.close();
    },
  };
}

/** Dismiss the first-run welcome dialog if it is showing. */
export async function dismissWelcome(session) {
  await waitFor(async () => (await session.bodyText()).includes("CC Switch"), {
    timeoutMs: 30000,
    what: "the main window to render",
  });
  try {
    const got = await waitFor(
      () => session.find("xpath", "//button[normalize-space()='Got it']"),
      { timeoutMs: 5000, what: "the welcome dialog" },
    );
    await session.click(got);
  } catch {
    // no welcome dialog on this run
  }
}

/** POST JSON to the local proxy (or anywhere) and return `{ status, text }`. */
export async function postJson(target, body, headers = {}) {
  const res = await fetch(target, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
  return { status: res.status, text: await res.text() };
}

export function readJson(file) {
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

export { waitFor };
