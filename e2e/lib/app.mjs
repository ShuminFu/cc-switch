// App sessions for the e2e suites (CCS-1408): each test group gets its own
// throw-away home, its own tauri-driver on free ports and its own app
// process, so one failing group cannot cascade into the next. A failing
// step leaves a screenshot and a DOM dump under e2e-artifacts/failures/.
//
// Drives the real desktop app through tauri-driver (W3C WebDriver) with a
// tiny dependency-free client, so the suites run with plain `node --test`.
//
// Environment:
//   CC_SWITCH_E2E_APP  path to the app binary (default: src-tauri/target/debug/cc-switch)
//   TAURI_DRIVER       path to tauri-driver (default: tauri-driver on PATH)
//   E2E_TIMEOUT_MS     per-step timeout (default 30000)
//   E2E_NATIVE_DRIVER  Windows: path to msedgedriver.exe
//   E2E_ARTIFACTS_DIR  screenshots, failure dumps, metrics.json (default: e2e-artifacts)

import { after, before, describe, it } from "node:test";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  byText,
  isolatedEnv,
  lit,
  loadEnglish,
  poll,
  slug,
  translator,
} from "./util.mjs";

export const ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
export const APP =
  process.env.CC_SWITCH_E2E_APP ??
  path.join(
    ROOT,
    "src-tauri",
    "target",
    "debug",
    process.platform === "win32" ? "cc-switch.exe" : "cc-switch",
  );
const DRIVER = process.env.TAURI_DRIVER ?? "tauri-driver";
export const TIMEOUT = Number(process.env.E2E_TIMEOUT_MS ?? 30000);
export const ARTIFACTS = path.resolve(
  ROOT,
  process.env.E2E_ARTIFACTS_DIR ?? "e2e-artifacts",
);
export const t = translator(loadEnglish(ROOT));
const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";

/** A free TCP port on 127.0.0.1. */
export function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

const DOM_DUMP_SCRIPT =
  "const btns = [...document.querySelectorAll('button')].slice(0, 80).map((b) => { const r = b.getBoundingClientRect(); const cs = getComputedStyle(b); return `${b.getAttribute('aria-label') || b.title || b.innerText.trim().slice(0, 30)} @${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.width)}x${Math.round(r.height)} vis=${cs.visibility} op=${cs.opacity} disp=${cs.display}`; }).join('\\n'); return location.href + ` [${innerWidth}x${innerHeight} dpr=${devicePixelRatio}]` + '\\n' + (document.body ? document.body.innerText.slice(0, 3000) : '<no body>') + '\\n--- buttons ---\\n' + btns";

/**
 * Starts tauri-driver and the app against a fresh home. `settings` seeds
 * ~/.cc-switch/settings.json; `seed(home)` writes any other fixture first.
 */
export async function launchApp(group, { settings = {}, seed } = {}) {
  if (!fs.existsSync(APP)) {
    throw new Error(
      `App binary not found at ${APP}; build it first (see e2e/smoke.test.mjs)`,
    );
  }
  const home = fs.mkdtempSync(
    path.join(os.tmpdir(), `cc-switch-e2e-${slug(group)}-`),
  );
  fs.mkdirSync(path.join(home, ".cc-switch"), { recursive: true });
  fs.writeFileSync(
    path.join(home, ".cc-switch", "settings.json"),
    JSON.stringify({ language: "en", ...settings }),
  );
  if (seed) await seed(home);
  const env = isolatedEnv(home);
  const port = await freePort();
  const nativePort = await freePort();
  const driverArgs = [
    "--port",
    String(port),
    "--native-port",
    String(nativePort),
  ];
  // Windows: tauri-driver needs the Edge WebDriver path.
  if (process.env.E2E_NATIVE_DRIVER) {
    driverArgs.push("--native-driver", process.env.E2E_NATIVE_DRIVER);
  }
  const driver = spawn(DRIVER, driverArgs, {
    env,
    stdio: ["ignore", "inherit", "inherit"],
  });
  const app = new AppSession({ group, home, env, port, driver });
  try {
    await poll(
      "tauri-driver",
      () => app.wd("GET", "/status").then(() => true),
      {
        timeout: 20000,
      },
    );
    app.launchedAt = Date.now();
    const session = await app.wd("POST", "/session", {
      capabilities: {
        alwaysMatch: {
          browserName: "wry",
          "tauri:options": { application: APP },
        },
      },
    });
    app.sessionId = session.sessionId;
    app.sessionReadyMs = Date.now() - app.launchedAt;
  } catch (e) {
    await app.stop();
    throw e;
  }
  return app;
}

export class AppSession {
  constructor({ group, home, env, port, driver }) {
    this.group = group;
    this.home = home;
    this.env = env;
    this.base = `http://127.0.0.1:${port}`;
    this.driver = driver;
    this.sessionId = null;
    this.servers = [];
  }

  async wd(method, url, body) {
    const res = await fetch(`${this.base}${url}`, {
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

  s(suffix) {
    return `/session/${this.sessionId}${suffix}`;
  }

  exec(script, args = []) {
    return this.wd("POST", this.s("/execute/sync"), { script, args });
  }

  /** Runs `script` with a `done(value)` callback (W3C execute/async). */
  execAsync(script, args = []) {
    return this.wd("POST", this.s("/execute/async"), {
      script: `const done = arguments[arguments.length - 1]; ${script}`,
      args,
    });
  }

  /** Calls a backend command through the app's own IPC bridge. */
  async invoke(command, args = {}) {
    const result = await this.execAsync(
      "window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1])" +
        ".then((value) => done({ ok: true, value }))" +
        ".catch((error) => done({ ok: false, error: typeof error === 'string' ? error : JSON.stringify(error) }));",
      [command, args],
    );
    if (!result.ok) throw new Error(`${command} failed: ${result.error}`);
    return result.value;
  }

  /** Like `invoke`, but resolves with the error text of a failing call. */
  async invokeError(command, args = {}) {
    try {
      await this.invoke(command, args);
    } catch (e) {
      return e.message;
    }
    throw new Error(`${command} was expected to fail`);
  }

  pageText() {
    return this.exec("return document.body ? document.body.innerText : ''");
  }

  domDump() {
    return this.exec(DOM_DUMP_SCRIPT);
  }

  /** Polls `fn`; a timeout includes a DOM dump. */
  waitFor(what, fn, timeout = TIMEOUT) {
    return poll(what, fn, { timeout, describe: () => this.domDump() });
  }

  async findAll(xpath) {
    const found = await this.wd("POST", this.s("/elements"), {
      using: "xpath",
      value: xpath,
    });
    return found.map((e) => e[ELEMENT]);
  }

  displayed(id) {
    return this.wd("GET", this.s(`/element/${id}/displayed`)).catch(
      () => false,
    );
  }

  attribute(id, name) {
    return this.wd("GET", this.s(`/element/${id}/attribute/${name}`));
  }

  /** First displayed element matching `xpath`. */
  find(xpath, what = xpath, timeout) {
    return this.waitFor(
      what,
      async () => {
        for (const id of await this.findAll(xpath)) {
          if (await this.displayed(id)) return id;
        }
        return null;
      },
      timeout,
    );
  }

  /** First element matching `xpath`, displayed or not (hover-only buttons). */
  findAny(xpath, what = xpath, timeout) {
    return this.waitFor(
      what,
      async () => (await this.findAll(xpath))[0] ?? null,
      timeout,
    );
  }

  // Dialog animations and fixed banners can make WebKit report "click
  // intercepted" (and hover-only buttons "not interactable"); fall back to
  // a DOM click on the same element, which still runs the React handlers.
  async click(id) {
    try {
      await this.wd("POST", this.s(`/element/${id}/click`), {});
    } catch (e) {
      const msg = String(e.message);
      if (
        !msg.includes("click intercepted") &&
        !msg.includes("not interactable")
      )
        throw e;
      await this.exec(
        "arguments[0].scrollIntoView({block: 'center'}); arguments[0].click();",
        [{ [ELEMENT]: id }],
      );
    }
  }

  type(id, text) {
    return this.wd("POST", this.s(`/element/${id}/value`), { text });
  }

  /** Replaces the value of an input (select all, delete, type). */
  async replaceText(id, text) {
    const selectAll = process.platform === "darwin" ? "\uE03D" : "\uE009";
    await this.type(id, `${selectAll}a\uE000\uE003`);
    await this.type(id, text);
  }

  /** Sends a key chord to the focused element (W3C actions). */
  async keys(...chord) {
    const down = chord.map((value) => ({ type: "keyDown", value }));
    const up = [...chord].reverse().map((value) => ({ type: "keyUp", value }));
    await this.wd("POST", this.s("/actions"), {
      actions: [{ type: "key", id: "keyboard", actions: [...down, ...up] }],
    });
    await this.wd("DELETE", this.s("/actions")).catch(() => {});
  }

  /** Waits until no CSS animation or transition is running. */
  settled(what = "animations to finish") {
    return this.waitFor(what, () =>
      this.exec(
        "return document.getAnimations().filter((a) => a.playState === 'running').length === 0",
      ),
    );
  }

  async screenshot(name, dir = ARTIFACTS) {
    const png = await this.wd("GET", this.s("/screenshot"));
    fs.mkdirSync(dir, { recursive: true });
    const file = path.join(dir, `${name}.png`);
    fs.writeFileSync(file, Buffer.from(png, "base64"));
    return file;
  }

  /** Screenshot and DOM dump of a failed step (CCS-1408). */
  async captureFailure(step) {
    const dir = path.join(ARTIFACTS, "failures");
    const name = `${slug(this.group)}--${slug(step)}`;
    fs.mkdirSync(dir, { recursive: true });
    try {
      await this.screenshot(name, dir);
    } catch (e) {
      fs.writeFileSync(
        path.join(dir, `${name}.screenshot-error.txt`),
        String(e),
      );
    }
    try {
      const html = await this.exec("return document.documentElement.outerHTML");
      fs.writeFileSync(path.join(dir, `${name}.html`), html);
      fs.writeFileSync(path.join(dir, `${name}.txt`), await this.domDump());
    } catch (e) {
      fs.writeFileSync(path.join(dir, `${name}.dom-error.txt`), String(e));
    }
  }

  /** Runs the app binary in CLI mode against this session's home. */
  cli(args, { timeout = 30000 } = {}) {
    const r = spawnSync(APP, args, {
      env: this.env,
      encoding: "utf8",
      timeout,
    });
    if (r.error) throw r.error;
    return { status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
  }

  /** An HTTP server owned by this session (closed by `stop`). */
  async serve(handler) {
    const server = http.createServer(handler);
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    this.servers.push(server);
    return `http://127.0.0.1:${server.address().port}`;
  }

  // ─── app-level helpers ─────────────────────────────────────

  /** Dismisses the first-run notice if it is shown. */
  async dismissFirstRun() {
    const confirm = await this.find(
      byText("button", t("firstRunNotice.confirm")),
      "first-run notice",
      Math.max(TIMEOUT, 90000),
    ).catch(() => null);
    if (confirm) await this.click(confirm);
    await this.find(
      `//button[@aria-label=${lit(t("common.add"))}]`,
      "main view",
    );
  }

  async openPalette() {
    await this.find(
      `//button[@aria-label=${lit(t("common.add"))}]`,
      "main view",
    );
    const input = `//input[@placeholder=${lit(t("palette.placeholder"))}]`;
    return this.waitFor("command palette", async () => {
      const open = await this.findAll(input);
      if (open.length) return open[0];
      await this.exec(
        "document.activeElement?.blur?.(); document.body.focus();",
      );
      await this.keys(process.platform === "darwin" ? "\uE03D" : "\uE009", "k");
      return (await this.findAll(input))[0] ?? null;
    });
  }

  /** Runs the palette command whose label is `label`. */
  async runCommand(label) {
    const input = await this.openPalette();
    await this.type(input, label);
    const item = await this.find(
      `//*[@cmdk-item and normalize-space(.)=${lit(label)}] | //*[@role='option' and contains(normalize-space(.), ${lit(label)})]`,
      `palette item "${label}"`,
    );
    await this.click(item);
  }

  /** Reloads the page (to show state changed behind the UI's back). */
  async reload() {
    await this.exec("location.reload()");
    await this.find(
      `//button[@aria-label=${lit(t("common.add"))}]`,
      "main view after reload",
    );
  }

  /** Adds a Claude provider through IPC (without writing live config). */
  addClaudeProvider(provider) {
    return this.invoke("add_provider", {
      app: "claude",
      provider,
      addToLive: false,
    });
  }

  currentProvider(app = "claude") {
    return this.invoke("get_current_provider", { app });
  }

  /**
   * Whether the smallest element holding `name` and the "In use" badge
   * holds no other provider name from `others` (the provider card).
   */
  providerCardInUse(name, others = []) {
    return this.exec(
      `const [name, others, inUse] = arguments;
       const cards = [...document.querySelectorAll('body *')].filter((e) => {
         const text = e.innerText || '';
         return text.includes(name) && text.includes(inUse);
       });
       if (!cards.length) return false;
       cards.sort((a, b) => a.innerText.length - b.innerText.length);
       return !others.some((o) => cards[0].innerText.includes(o));`,
      [name, others, t("provider.inUse")],
    );
  }

  async goBack() {
    await this.click(
      await this.find(`//button[@aria-label=${lit(t("common.back"))}]`, "back"),
    );
    await this.find(
      `//button[@aria-label=${lit(t("common.add"))}]`,
      "main view",
    );
  }

  async stop() {
    if (this.sessionId) {
      await this.wd("DELETE", this.s("")).catch(() => {});
    }
    this.driver?.kill();
    for (const server of this.servers) server.close();
    if (this.home) {
      fs.rmSync(this.home, { recursive: true, force: true, maxRetries: 5 });
    }
  }
}

/**
 * A test group with its own app session: `fn(step, ctx)` declares steps
 * with `step(name, async (app) => …, options?)` (node:test options such
 * as `skip`). Steps run in order on the group's app; a failing step
 * captures a screenshot and DOM dump, and the steps after it are skipped
 * instead of failing for the same reason.
 */
export function appGroup(name, options, fn) {
  describe(name, () => {
    const ctx = { app: null, failed: null };
    before(async () => {
      ctx.app = await launchApp(name, options);
    });
    after(async () => {
      await ctx.app?.stop();
    });
    const step = (title, body, stepOptions = {}) =>
      it(title, stepOptions, async (t) => {
        if (ctx.failed) {
          t.skip(`an earlier step failed: ${ctx.failed}`);
          return;
        }
        try {
          await body(ctx.app);
        } catch (e) {
          ctx.failed = title;
          await ctx.app?.captureFailure(title).catch(() => {});
          throw e;
        }
      });
    fn(step, ctx);
  });
}
