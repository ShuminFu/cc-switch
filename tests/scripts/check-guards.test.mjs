// CCS-1420: the backend source guards, each with a passing and a failing
// fixture; ratchets fail below their baseline too.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import {
  BLOCK_ON_BASELINE,
  checkAppTypeMatches,
  checkBlockOn,
  checkRequestBodyLimit,
  checkSharedFileWrites,
  productionLines,
} from "../../scripts/check-guards.mjs";

const repo = path.resolve(__dirname, "../..");
const dirs = [];

/** A fixture repository with the given files. */
function fixture(files) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "guards-"));
  dirs.push(root);
  for (const [rel, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
    fs.writeFileSync(path.join(root, rel), text);
  }
  return root;
}

afterEach(() => {
  for (const dir of dirs.splice(0))
    fs.rmSync(dir, { recursive: true, force: true });
});

const blockOnFile = (n) =>
  Array.from(
    { length: n },
    (_, i) => `let v${i} = tauri::async_runtime::block_on(f());`,
  ).join("\n");

describe("productionLines", () => {
  it("stops at the test module", () => {
    const lines = productionLines(
      "a\n#[cfg(test)]\nfn helper() {}\nb\n#[cfg(test)]\nmod tests {\nc\n}",
    );
    expect(lines.map((l) => l.line)).toEqual(["a", "fn helper() {}", "b"]);
  });
});

describe("block_on ratchet", () => {
  it("passes at the baseline", () => {
    const root = fixture({ "src-tauri/src/a.rs": blockOnFile(3) });
    expect(checkBlockOn(root, 3)).toMatchObject({ ok: true });
  });

  it("fails above the baseline", () => {
    const root = fixture({ "src-tauri/src/a.rs": blockOnFile(4) });
    const r = checkBlockOn(root, 3);
    expect(r.ok).toBe(false);
    expect(r.messages[0]).toContain("found 4 block_on call sites");
  });

  it("fails below the baseline and names the new one", () => {
    const root = fixture({ "src-tauri/src/a.rs": blockOnFile(2) });
    const r = checkBlockOn(root, 3);
    expect(r.ok).toBe(false);
    expect(r.messages.join("\n")).toContain("BLOCK_ON_BASELINE");
    expect(r.messages.join("\n")).toContain("to 2");
  });

  it("the repository matches its baseline", () => {
    expect(checkBlockOn(repo)).toMatchObject({ ok: true });
    expect(BLOCK_ON_BASELINE).toBeGreaterThan(0);
  });
});

describe("request body limit", () => {
  const files = ["src-tauri/src/proxy/handlers.rs"];

  it("passes bounded reads and test-module code", () => {
    const root = fixture({
      [files[0]]:
        "let b = read_limited_body(body, limit).await?;\n#[cfg(test)]\nmod tests {\n let x = body.collect().await;\n}",
    });
    expect(checkRequestBodyLimit(root, files)).toMatchObject({ ok: true });
  });

  it("fails on collect() and to_bytes(.., usize::MAX)", () => {
    const root = fixture({
      [files[0]]:
        "let b = body.collect().await;\nlet c = to_bytes(req, usize::MAX).await;",
    });
    const r = checkRequestBodyLimit(root, files);
    expect(r.ok).toBe(false);
    expect(r.messages).toHaveLength(3);
  });

  it("fails when a guarded file is missing", () => {
    const root = fixture({});
    expect(checkRequestBodyLimit(root, files).ok).toBe(false);
  });
});

describe("shared-file writes", () => {
  const modules = ["src-tauri/src/claude_mcp.rs"];
  const guardedDirs = ["src-tauri/src/mcp"];

  it("passes exempt writes and writes in test modules", () => {
    const root = fixture({
      [modules[0]]:
        "shared_file::update_json_file(&p, f)?;\nfs::write(&p, s)?; // shared-file: exempt (cc-switch only)\n#[cfg(test)]\nmod tests {\n fs::write(&p, s).unwrap();\n}",
      "src-tauri/src/mcp/codex.rs": "let x = 1;",
    });
    expect(checkSharedFileWrites(root, modules, guardedDirs)).toMatchObject({
      ok: true,
    });
  });

  it("fails on a direct write in a guarded module or directory", () => {
    const root = fixture({
      [modules[0]]: "atomic_write(&p, b)?;",
      "src-tauri/src/mcp/codex.rs": "let f = File::create(&p)?;",
    });
    const r = checkSharedFileWrites(root, modules, guardedDirs);
    expect(r.ok).toBe(false);
    expect(r.messages[0]).toContain("claude_mcp.rs:1");
    expect(r.messages[1]).toContain("mcp/codex.rs:1");
  });
});

describe("AppType match arms", () => {
  const arm =
    "match app { AppType::Claude => 1, AppType::Codex | AppType::Gemini => 2 }\n";

  it("passes arms in allowed files and test files", () => {
    const root = fixture({
      "src-tauri/src/services/provider/adapters.rs": arm,
      "src-tauri/src/foo/tests.rs": arm,
      "src-tauri/src/bar.rs": `fn x() {}\n#[cfg(test)]\nmod tests {\n${arm}}`,
    });
    expect(
      checkAppTypeMatches(root, { "services/provider/adapters.rs": "x" }, {}),
    ).toMatchObject({
      ok: true,
    });
  });

  it("fails arms in any other file", () => {
    const root = fixture({ "src-tauri/src/bar.rs": arm });
    const r = checkAppTypeMatches(root, {}, {});
    expect(r.ok).toBe(false);
    expect(r.messages[0]).toContain("bar.rs has 1 AppType match arms");
  });

  it("ratchets both ways", () => {
    const root = fixture({ "src-tauri/src/bar.rs": arm + arm });
    expect(checkAppTypeMatches(root, {}, { "bar.rs": 2 }).ok).toBe(true);
    expect(
      checkAppTypeMatches(root, {}, { "bar.rs": 1 }).messages[0],
    ).toContain("ratchet 1");
    expect(
      checkAppTypeMatches(root, {}, { "bar.rs": 3 }).messages[0],
    ).toContain("lower it in APP_TYPE_RATCHET to 2");
    expect(
      checkAppTypeMatches(root, {}, { "gone.rs": 1 }).messages.join("\n"),
    ).toContain("no longer exists");
  });
});

describe("CLI and the shell wrappers CI calls", () => {
  it("every guard passes on the repository", () => {
    const r = spawnSync("node", ["scripts/check-guards.mjs", "all"], {
      cwd: repo,
      encoding: "utf8",
    });
    expect(r.status, r.stderr).toBe(0);
  });

  it("fails on a fixture and rejects unknown guards", () => {
    const root = fixture({
      "src-tauri/src/a.rs": blockOnFile(BLOCK_ON_BASELINE + 1),
    });
    const fail = spawnSync(
      "node",
      ["scripts/check-guards.mjs", "block-on", "--root", root],
      {
        cwd: repo,
        encoding: "utf8",
      },
    );
    expect(fail.status).toBe(1);
    expect(fail.stderr).toContain("block_on call sites");
    const unknown = spawnSync("node", ["scripts/check-guards.mjs", "nope"], {
      cwd: repo,
      encoding: "utf8",
    });
    expect(unknown.status).toBe(2);
  });

  it.each([
    ["check-block-on.sh", "block-on"],
    ["check-request-body-limit.sh", "request-body-limit"],
    ["check-shared-file-writes.sh", "shared-file-writes"],
    ["check-app-type-matches.sh", "app-type-matches"],
  ])("%s delegates to the %s guard", (script, guard) => {
    const text = fs.readFileSync(path.join(repo, "scripts", script), "utf8");
    expect(text).toContain(`check-guards.mjs" ${guard}`);
  });
});
