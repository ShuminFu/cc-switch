// DX-04: WebdriverIO + tauri-driver config for desktop E2E tests.
//
// Runs on Linux only (tauri-driver drives WebKitWebDriver; there is no
// WebDriver for WKWebView on macOS). CI builds the app with
// `pnpm tauri build --debug --no-bundle`, installs `tauri-driver` with
// cargo and runs this under xvfb. See docs/dev/testing.md.
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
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

export const config: WebdriverIO.Config = {
  runner: "local",
  hostname: "127.0.0.1",
  port: 4444,
  specs: ["./specs/**/*.e2e.ts"],
  // One app window at a time: the specs share one seeded HOME and run in
  // file order (app start → switch → settings).
  maxInstances: 1,
  capabilities: [
    {
      // tauri-driver accepts the generic browser name and starts the app.
      browserName: "wry",
      "tauri:options": { application },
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
    // Workers inherit the environment, so specs can find the seeded HOME.
    process.env.CC_SWITCH_E2E_HOME ??= createSeededHome();
  },

  beforeSession() {
    const home = process.env.CC_SWITCH_E2E_HOME;
    if (!home) throw new Error("CC_SWITCH_E2E_HOME is not set");
    // tauri-driver → WebKitWebDriver → app all inherit this environment, so
    // the app only ever sees the throwaway HOME.
    tauriDriver = spawn(tauriDriverBin, [], {
      stdio: ["ignore", "inherit", "inherit"],
      env: {
        ...process.env,
        HOME: home,
        CC_SWITCH_TEST_HOME: home,
        XDG_CONFIG_HOME: join(home, ".config"),
        XDG_DATA_HOME: join(home, ".local", "share"),
        XDG_CACHE_HOME: join(home, ".cache"),
        LANG: "en_US.UTF-8",
        LC_ALL: "en_US.UTF-8",
      },
    });
  },

  afterSession() {
    tauriDriver?.kill();
    tauriDriver = undefined;
  },
};
