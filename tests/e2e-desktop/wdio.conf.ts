// DX-04: WebdriverIO + tauri-driver config for desktop E2E tests.
//
// Runs on Linux only (tauri-driver drives WebKitWebDriver; there is no
// WebDriver for WKWebView on macOS). CI builds the app with
// `pnpm tauri build --debug --no-bundle`, installs `tauri-driver` with
// cargo and runs this under xvfb. See docs/dev/testing.md.
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { browser } from "@wdio/globals";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createSeededHome } from "./support/home.ts";

const here = fileURLToPath(new URL(".", import.meta.url));
const application =
  process.env.CC_SWITCH_E2E_APP ??
  resolve(here, "../../src-tauri/target/debug/cc-switch");
const tauriDriverBin =
  process.env.TAURI_DRIVER ?? join(homedir(), ".cargo", "bin", "tauri-driver");

let tauriDriver: ChildProcess | undefined;

/**
 * The host environment minus provider variables (ANTHROPIC_*, OPENAI_*, …):
 * the app would report them as conflicts (a banner over the header) and
 * could pick up real keys.
 */
const PROVIDER_ENV =
  /^(ANTHROPIC|CLAUDE|OPENAI|CODEX|GEMINI|GOOGLE|OPENROUTER)/i;
const hostEnv = Object.fromEntries(
  Object.entries(process.env).filter(([k]) => !PROVIDER_ENV.test(k)),
);

// CA-11: a flaky spec is listed in quarantine.json (with an issue link) and
// runs in its own non-gating CI step (`pnpm test:quarantine`); specs are
// never retried, so flakiness stays visible.
const quarantine = (
  JSON.parse(readFileSync(resolve(here, "quarantine.json"), "utf8")) as {
    specs: { spec: string; reason: string }[];
  }
).specs.map((q) => resolve(here, q.spec));
const runQuarantine = process.env.CC_SWITCH_E2E_QUARANTINE === "1";

export const config: WebdriverIO.Config = {
  runner: "local",
  hostname: "127.0.0.1",
  port: 4444,
  specs: runQuarantine ? quarantine : ["./specs/**/*.e2e.ts"],
  exclude: runQuarantine ? [] : quarantine,
  // One app window at a time (fixed proxy and fake-upstream ports). Each
  // spec file gets a fresh seeded HOME (beforeSession).
  maxInstances: 1,
  specFileRetries: 0,
  capabilities: [
    {
      // tauri-driver accepts the generic browser name and starts the app.
      browserName: "wry",
      "tauri:options": { application },
      // WebKitWebDriver has no WebDriver BiDi: without this, wdio v9 asks
      // for `webSocketUrl` and the session is refused.
      "wdio:enforceWebDriverClassic": true,
    } as WebdriverIO.Capabilities,
  ],
  logLevel: "warn",
  waitforTimeout: 15_000,
  connectionRetryTimeout: 120_000,
  connectionRetryCount: 2,
  framework: "mocha",
  reporters: ["spec"],
  mochaOpts: { ui: "bdd", timeout: 120_000 },

  onPrepare() {
    if (!existsSync(application)) {
      throw new Error(
        `App binary not found at ${application}; run \`pnpm tauri build --debug --no-bundle\` first or set CC_SWITCH_E2E_APP.`,
      );
    }
  },

  beforeSession() {
    // Runs in the spec's worker: the spec reads the same variable.
    const home = createSeededHome();
    process.env.CC_SWITCH_E2E_HOME = home;
    // tauri-driver → WebKitWebDriver → app all inherit this environment, so
    // the app only ever sees the throwaway HOME.
    tauriDriver = spawn(tauriDriverBin, [], {
      stdio: ["ignore", "inherit", "inherit"],
      env: {
        ...hostEnv,
        HOME: home,
        CC_SWITCH_TEST_HOME: home,
        XDG_CONFIG_HOME: join(home, ".config"),
        XDG_DATA_HOME: join(home, ".local", "share"),
        XDG_CACHE_HOME: join(home, ".cache"),
        LANG: "en_US.UTF-8",
        LC_ALL: "en_US.UTF-8",
      },
    });
    // afterSession does not run when the session could not be created.
    process.once("exit", () => tauriDriver?.kill());
  },

  // CA-11: a screenshot of every failure (uploaded with the artifacts).
  async afterTest(test, _context, { passed }) {
    if (passed) return;
    mkdirSync(resolve(here, "artifacts"), { recursive: true });
    const name = test.title.replace(/[^a-z0-9]+/gi, "-").slice(0, 80);
    await browser.saveScreenshot(
      resolve(here, "artifacts", `failed-${name}.png`),
    );
  },

  afterSession() {
    tauriDriver?.kill();
    tauriDriver = undefined;
  },
};
