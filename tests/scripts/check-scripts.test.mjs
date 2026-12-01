// CCS-1420: check scripts without tests of their own get a passing and a
// failing fixture: check-i18n.mjs, check-bundle-budget.mjs, ipc-types.mjs.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";

const repo = path.resolve(__dirname, "../..");
const dirs = [];

function fixture(files) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "check-scripts-"));
  dirs.push(root);
  for (const [rel, content] of Object.entries(files)) {
    const file = path.join(root, rel);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(
      file,
      typeof content === "string" ? content : JSON.stringify(content),
    );
    if (rel.startsWith("bin/")) fs.chmodSync(file, 0o755);
  }
  return root;
}

afterEach(() => {
  for (const dir of dirs.splice(0)) {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

function run(script, env, args = []) {
  return spawnSync(
    process.execPath,
    [path.join(repo, "scripts", script), ...args],
    {
      cwd: repo,
      encoding: "utf8",
      env: { ...process.env, ...env },
    },
  );
}

describe("check-i18n.mjs", () => {
  const sameAsEnglish = { patterns: [], keys: {} };
  const component = (key) => `export const A = () => <p>{t("${key}")}</p>;\n`;

  it("passes a consistent fixture", () => {
    const root = fixture({
      "src/i18n/locales/en.json": { app: { title: "Title" } },
      "src/i18n/locales/zh.json": { app: { title: "标题" } },
      "src/A.tsx": component("app.title"),
      "scripts/i18n-same-as-english.json": sameAsEnglish,
    });
    const r = run("check-i18n.mjs", { CHECK_ROOT: root });
    expect(r.status, r.stderr).toBe(0);
  });

  it("fails on a missing key, a used key that does not exist and an untranslated value", () => {
    const root = fixture({
      "src/i18n/locales/en.json": { app: { title: "Title", extra: "Extra" } },
      "src/i18n/locales/zh.json": { app: { title: "Title" } },
      "src/A.tsx": component("app.missing"),
      "scripts/i18n-same-as-english.json": sameAsEnglish,
    });
    const r = run("check-i18n.mjs", { CHECK_ROOT: root });
    expect(r.status).toBe(1);
    expect(r.stderr).toContain("app.extra");
    expect(r.stderr).toContain("app.missing");
    expect(r.stderr).toContain("[untranslated]");
  });
});

describe("check-bundle-budget.mjs", () => {
  const report = (bytes, initialModules = ["src/main.tsx"]) => ({
    startupBytes: bytes,
    initialBytes: bytes,
    initialModules,
    chunks: [
      {
        file: "assets/index.js",
        bytes,
        initial: true,
        topModules: [{ id: "src/main.tsx", bytes }],
      },
    ],
  });

  it("passes under the budget", () => {
    const root = fixture({ "dist/bundle-report.json": report(1_000_000) });
    const r = run("check-bundle-budget.mjs", { CHECK_ROOT: root });
    expect(r.status, r.stderr).toBe(0);
  });

  it("fails over the budget and names the largest chunks", () => {
    const root = fixture({ "dist/bundle-report.json": report(2_000_000) });
    const r = run("check-bundle-budget.mjs", { CHECK_ROOT: root });
    expect(r.status).toBe(1);
    expect(r.stderr).toContain("over budget");
    expect(r.stderr).toContain("assets/index.js");
  });

  it("fails when a forbidden module is in the startup bundle (CCS-1104)", () => {
    const root = fixture({
      "dist/bundle-report.json": report(1_000_000, [
        "src/main.tsx",
        "cmdk/dist/index.mjs",
      ]),
    });
    const r = run("check-bundle-budget.mjs", { CHECK_ROOT: root });
    expect(r.status).toBe(1);
    expect(r.stderr).toContain("cmdk/dist/index.mjs");
  });

  it("fails without a report", () => {
    const r = run("check-bundle-budget.mjs", { CHECK_ROOT: fixture({}) });
    expect(r.status).toBe(1);
    expect(r.stderr).toContain("run pnpm build:renderer first");
  });
});

describe.skipIf(process.platform === "win32")("ipc-types.mjs", () => {
  // A stand-in `cargo` that records its arguments and exits with $FAKE_EXIT.
  const fakeCargo = () =>
    fixture({
      "bin/cargo": `#!/bin/sh\necho "$@" > "$FAKE_LOG"\necho "update=$CC_SWITCH_UPDATE_IPC_TYPES" >> "$FAKE_LOG"\nexit "$FAKE_EXIT"\n`,
    });

  function runIpc(exitCode, args) {
    const bin = fakeCargo();
    const log = path.join(bin, "log.txt");
    const r = run(
      "ipc-types.mjs",
      {
        PATH: `${path.join(bin, "bin")}${path.delimiter}${process.env.PATH}`,
        FAKE_LOG: log,
        FAKE_EXIT: String(exitCode),
        CC_SWITCH_UPDATE_IPC_TYPES: "",
      },
      args,
    );
    return { ...r, log: fs.readFileSync(log, "utf8") };
  }

  it("--check passes when the ipc_types test passes, without updating", () => {
    const r = runIpc(0, ["--check"]);
    expect(r.status).toBe(0);
    expect(r.log).toContain("--lib ipc_types::");
    expect(r.log).toContain("update=\n");
    expect(r.stdout).toContain("matches the Rust IPC types");
  });

  it("--check fails with the regeneration hint when the file is stale", () => {
    const r = runIpc(1, ["--check"]);
    expect(r.status).toBe(1);
    expect(r.stderr).toContain("pnpm gen:ipc-types");
  });

  it("regenerates with CC_SWITCH_UPDATE_IPC_TYPES=1", () => {
    const r = runIpc(0, []);
    expect(r.status).toBe(0);
    expect(r.log).toContain("update=1");
  });
});
