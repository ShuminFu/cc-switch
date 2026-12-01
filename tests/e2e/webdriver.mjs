// QA-11: a minimal W3C WebDriver client for tauri-driver.
//
// tauri-driver speaks plain W3C WebDriver over HTTP, so a few fetch calls are
// all the smoke test needs; no WebdriverIO / Selenium dependency to install,
// audit or keep in the lockfile.

import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";

const ELEMENT_KEY = "element-6066-11e4-a52e-4f735466cecf";

export function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function freePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.once("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
  });
}

/** Poll `fn` until it returns a truthy value or `timeoutMs` passes. */
export async function waitFor(
  fn,
  { timeoutMs = 15000, intervalMs = 100, what = "condition" } = {},
) {
  const deadline = Date.now() + timeoutMs;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const value = await fn();
      if (value) return value;
    } catch (e) {
      lastError = e;
    }
    await sleep(intervalMs);
  }
  throw new Error(
    `timed out after ${timeoutMs} ms waiting for ${what}${lastError ? `: ${lastError.message}` : ""}`,
  );
}

/**
 * Start tauri-driver on a free port. `env` (the complete environment, default
 * this process's) is passed to the driver, which passes it on to the
 * application it launches (HOME, keychain switch, ...).
 */
export async function startTauriDriver({ env = process.env, logFile } = {}) {
  const port = await freePort();
  const nativePort = await freePort();
  const args = ["--port", String(port), "--native-port", String(nativePort)];
  if (process.env.NATIVE_DRIVER)
    args.push("--native-driver", process.env.NATIVE_DRIVER);
  const out = logFile ? fs.openSync(logFile, "a") : "ignore";
  const child = spawn(process.env.TAURI_DRIVER ?? "tauri-driver", args, {
    env,
    stdio: ["ignore", out, out],
  });
  const base = `http://127.0.0.1:${port}`;
  await waitFor(
    async () => {
      const r = await fetch(`${base}/status`);
      return r.ok;
    },
    { timeoutMs: 20000, what: "tauri-driver to listen" },
  );
  return { base, child, stop: () => child.kill("SIGTERM") };
}

export class Session {
  constructor(base, id) {
    this.base = base;
    this.id = id;
  }

  static async create(base, application, { args = [] } = {}) {
    const res = await fetch(`${base}/session`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        capabilities: {
          alwaysMatch: {
            browserName: "wry",
            "tauri:options": { application, args },
          },
        },
      }),
    });
    const json = await res.json();
    if (!res.ok) throw new Error(`new session failed: ${JSON.stringify(json)}`);
    return new Session(base, json.value.sessionId);
  }

  async cmd(method, path, body) {
    const res = await fetch(`${this.base}/session/${this.id}${path}`, {
      method,
      headers: { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const json = await res.json().catch(() => ({}));
    if (!res.ok) {
      const err = new Error(
        `${method} ${path}: ${json?.value?.error ?? res.status} ${json?.value?.message ?? ""}`,
      );
      err.webdriver = json?.value?.error;
      throw err;
    }
    return json.value;
  }

  /** Run `body` (a function body) in the page; `args` are `arguments[i]`. */
  execute(script, args = []) {
    return this.cmd("POST", "/execute/sync", { script, args });
  }

  /** Run async code in the page; the last argument is the done callback. */
  executeAsync(script, args = []) {
    return this.cmd("POST", "/execute/async", { script, args });
  }

  /**
   * Call a backend command through the app's own IPC, as the UI does.
   * Resolves to `{ ok, value }` / `{ ok: false, error }`.
   */
  async invoke(command, payload = {}) {
    const result = await this.executeAsync(
      `const [cmd, payload, done] = arguments;
       window.__TAURI_INTERNALS__.invoke(cmd, payload)
         .then((value) => done({ ok: true, value: value ?? null }))
         .catch((error) => done({ ok: false, error: String(error?.message ?? error) }));`,
      [command, payload],
    );
    return result;
  }

  async invokeOk(command, payload = {}) {
    const r = await this.invoke(command, payload);
    if (!r.ok) throw new Error(`${command} failed: ${r.error}`);
    return r.value;
  }

  async find(using, value) {
    const el = await this.cmd("POST", "/element", { using, value });
    return el[ELEMENT_KEY];
  }

  async findAll(using, value) {
    const els = await this.cmd("POST", "/elements", { using, value });
    return els.map((e) => e[ELEMENT_KEY]);
  }

  click(el) {
    return this.cmd("POST", `/element/${el}/click`, {});
  }

  /** Move the pointer over `el` (reveals hover-only controls). */
  hover(el) {
    return this.cmd("POST", "/actions", {
      actions: [
        {
          type: "pointer",
          id: "mouse",
          parameters: { pointerType: "mouse" },
          actions: [
            {
              type: "pointerMove",
              duration: 0,
              origin: { [ELEMENT_KEY]: el },
              x: 0,
              y: 0,
            },
          ],
        },
      ],
    });
  }

  text(el) {
    return this.cmd("GET", `/element/${el}/text`);
  }

  /** Visible text of the whole document. */
  bodyText() {
    return this.execute("return document.body.innerText;");
  }

  async screenshot(file) {
    const b64 = await this.cmd("GET", "/screenshot");
    fs.writeFileSync(file, Buffer.from(b64, "base64"));
  }

  async delete() {
    try {
      await this.cmd("DELETE", "");
    } catch {
      // the app may already be gone
    }
  }
}
