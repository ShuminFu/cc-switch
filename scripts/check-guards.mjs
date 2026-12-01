#!/usr/bin/env node
// CCS-1420: the backend source guards, in one tested script
// (tests/scripts/check-guards.test.mjs). The scripts/check-*.sh files that
// CI calls are thin wrappers around it.
//
//   node scripts/check-guards.mjs [block-on|request-body-limit|
//                                  shared-file-writes|app-type-matches|all]
//                                 [--root <repo>]
//
// Ratchets go both ways: a count above its baseline fails, and so does a
// count below it ("lower the baseline to N"), so removed call sites lower
// the baseline instead of leaving room for new ones.
//
// Runs on the runner's system Node (the backend-static job has no
// setup-node step): no dependencies, Node 18 APIs only.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const defaultRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

/** Every `.rs` file under `dir`, as paths relative to `dir` with `/`. */
function rustFiles(dir) {
  const out = [];
  const walk = (rel) => {
    for (const entry of fs.readdirSync(path.join(dir, rel), {
      withFileTypes: true,
    })) {
      const child = rel ? `${rel}/${entry.name}` : entry.name;
      if (entry.isDirectory()) walk(child);
      else if (entry.name.endsWith(".rs")) out.push(child);
    }
  };
  if (fs.existsSync(dir)) walk("");
  return out.sort();
}

/**
 * Lines of production code: everything before the first `#[cfg(test)]`
 * that is followed by a `mod` line (the test module at the end of a file).
 */
export function productionLines(text) {
  const lines = text.split("\n");
  const out = [];
  let pending = false;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^#\[cfg\(test\)\]/.test(line)) {
      pending = true;
      continue;
    }
    if (pending && /^(pub(\([a-z]+\))? )?mod /.test(line)) break;
    pending = false;
    out.push({ n: i + 1, line });
  }
  return out;
}

// ---------------------------------------------------------------------------
// block_on call sites (two-way ratchet).

/** Lower this when call sites are removed; the check fails until you do. */
export const BLOCK_ON_BASELINE = 31;
const BLOCK_ON = /executor::block_on|async_runtime::block_on/;

export function checkBlockOn(root, baseline = BLOCK_ON_BASELINE) {
  const src = path.join(root, "src-tauri/src");
  let count = 0;
  for (const file of rustFiles(src)) {
    for (const line of fs
      .readFileSync(path.join(src, file), "utf8")
      .split("\n")) {
      if (BLOCK_ON.test(line)) count++;
    }
  }
  if (count > baseline) {
    return {
      ok: false,
      messages: [
        `error: found ${count} block_on call sites in src-tauri/src (baseline ${baseline}).`,
        "Use async code or tokio::task::spawn_blocking instead of block_on.",
      ],
    };
  }
  if (count < baseline) {
    return {
      ok: false,
      messages: [
        `error: found ${count} block_on call sites, below the baseline ${baseline}.`,
        `Lower BLOCK_ON_BASELINE in scripts/check-guards.mjs to ${count}.`,
      ],
    };
  }
  return {
    ok: true,
    messages: [`block_on call sites: ${count} (baseline ${baseline})`],
  };
}

// ---------------------------------------------------------------------------
// Request bodies are read with a limit (CCS-402).

export const REQUEST_BODY_FILES = [
  "src-tauri/src/proxy/handlers.rs",
  "src-tauri/src/proxy/server.rs",
  "src-tauri/src/proxy/trace.rs",
  "src-tauri/src/proxy/handler_context.rs",
];

export function checkRequestBodyLimit(root, files = REQUEST_BODY_FILES) {
  const messages = [];
  for (const rel of files) {
    const file = path.join(root, rel);
    if (!fs.existsSync(file)) {
      messages.push(
        `error: guarded file ${rel} is missing; update scripts/check-guards.mjs`,
      );
      continue;
    }
    const text = fs
      .readFileSync(file, "utf8")
      .replace(/\n#\[cfg\(test\)\]\nmod tests[\s\S]*/, "");
    for (const _ of text.matchAll(
      /\b(?:req_body|request_body|body)\s*\.\s*collect\(\)\s*\.\s*await/g,
    )) {
      messages.push(`${rel}: unbounded .collect() on a request body`);
    }
    for (const _ of text.matchAll(/to_bytes\([^;]*?usize::MAX/g)) {
      messages.push(`${rel}: to_bytes(.., usize::MAX) on a request body`);
    }
  }
  if (messages.length) {
    messages.push(
      "error: read request bodies with proxy::ingress::read_limited_body.",
    );
    return { ok: false, messages };
  }
  return { ok: true, messages: ["request body reads: all bounded"] };
}

// ---------------------------------------------------------------------------
// Files other CLIs also write go through shared_file.rs (CCS-611): process-
// wide lock, changed-on-disk check, re-read-and-merge.
//
// Guarded modules (outside their #[cfg(test)] sections): the MCP projections
// (~/.claude.json, Codex/Grok config.toml, Gemini settings.json, OpenCode,
// Hermes), the Claude plugins file, OpenCode's opencode.json(c), OpenClaw's
// openclaw.json and Hermes' config.yaml. A direct write is allowed only on a
// line carrying `shared-file: exempt (<reason>)`.
//
// Not guarded, by design: the provider live files written by a switch go
// through the switch transaction instead (services/provider/live.rs:
// snapshot + rollback across files, user-owned keys re-read from the live
// file right before the write, CCS-410/411).

export const SHARED_FILE_MODULES = [
  "src-tauri/src/claude_mcp.rs",
  "src-tauri/src/claude_plugin.rs",
  "src-tauri/src/gemini_mcp.rs",
  "src-tauri/src/opencode_config.rs",
  "src-tauri/src/openclaw_config.rs",
  "src-tauri/src/hermes_config.rs",
];
const SHARED_FILE_DIRS = ["src-tauri/src/mcp"];
const DIRECT_WRITE =
  /(^|[^_A-Za-z0-9])(atomic_write|atomic_write_with_mode|write_text_file|write_json_file)\(|fs::write\(|File::create\(|OpenOptions::new\(\)/;

export function checkSharedFileWrites(
  root,
  modules = SHARED_FILE_MODULES,
  dirs = SHARED_FILE_DIRS,
) {
  const files = [...modules];
  for (const dir of dirs) {
    const abs = path.join(root, dir);
    if (!fs.existsSync(abs)) continue;
    for (const name of fs.readdirSync(abs).sort()) {
      if (name.endsWith(".rs")) files.push(`${dir}/${name}`);
    }
  }
  const messages = [];
  for (const rel of files) {
    const file = path.join(root, rel);
    if (!fs.existsSync(file)) {
      messages.push(
        `error: guarded file ${rel} is missing; update scripts/check-guards.mjs`,
      );
      continue;
    }
    for (const { n, line } of productionLines(fs.readFileSync(file, "utf8"))) {
      if (DIRECT_WRITE.test(line) && !line.includes("shared-file: exempt")) {
        messages.push(`${rel}:${n}: ${line}`);
      }
    }
  }
  if (messages.length) {
    messages.push(
      "error: direct writes to files other CLIs also write (see above).",
      "Use crate::shared_file::update_text_file / update_json_file, or mark a",
      "write to a cc-switch-only file with 'shared-file: exempt (<reason>)'.",
    );
    return { ok: false, messages };
  }
  return {
    ok: true,
    messages: [`shared-file write guard: ${files.length} modules clean`],
  };
}

// ---------------------------------------------------------------------------
// Per-app behaviour lives in the app adapters (CCS-608): AppAdapter and its
// capabilities in services/provider/adapters/, not `match app_type {
// AppType::X => … }` arms spread over the codebase. Counts arms in
// production code (test modules and test files excluded).

/** Files that may contain `AppType::X =>` arms, with the reason. */
export const APP_TYPE_ALLOWED = {
  "services/provider/adapters/mod.rs": "adapter implementations",
  "app_config.rs": "AppType definition and per-app persisted fields",
  "settings.rs": "per-app fields of the settings schema",
  "services/profile.rs": "persisted per-scope profile schema",
  "services/proxy/takeover.rs": "proxy area (CCS-601/602)",
  "services/proxy/hot_switch.rs": "proxy area (CCS-601/602)",
  "proxy/providers/mod.rs": "proxy area (CCS-601/602)",
  "services/stream_check.rs": "proxy area (CCS-601/602)",
};
/**
 * Temporary exceptions: file -> arm count. Two-way like the block_on
 * baseline (lower the number when you migrate an arm). Empty since CCS-608.
 */
export const APP_TYPE_RATCHET = {};
const APP_TYPE_ARM = /AppType::[A-Za-z]+ *(\|[^=]*)?=>/;

export function checkAppTypeMatches(
  root,
  allowed = APP_TYPE_ALLOWED,
  ratchet = APP_TYPE_RATCHET,
) {
  const src = path.join(root, "src-tauri/src");
  const messages = [];
  const seen = new Set();
  for (const file of rustFiles(src)) {
    if (/(^|\/)(tests|[^/]*_tests)\.rs$|(^|\/)tests\//.test(file)) continue;
    const n = productionLines(
      fs.readFileSync(path.join(src, file), "utf8"),
    ).filter(({ line }) => APP_TYPE_ARM.test(line)).length;
    if (file in ratchet) seen.add(file);
    if (n === 0 && !(file in ratchet)) continue;
    if (file in allowed) continue;
    if (file in ratchet) {
      if (n > ratchet[file]) {
        messages.push(
          `error: ${file} has ${n} AppType match arms (ratchet ${ratchet[file]}); add a capability to AppAdapter instead.`,
        );
      } else if (n < ratchet[file]) {
        messages.push(
          `error: ${file} has ${n} AppType match arms, below its ratchet ${ratchet[file]}; lower it in APP_TYPE_RATCHET to ${n}${n === 0 ? " (remove the entry)" : ""}.`,
        );
      }
      continue;
    }
    messages.push(
      `error: ${file} has ${n} AppType match arms; per-app behaviour belongs in an AppAdapter capability.`,
    );
  }
  for (const file of Object.keys(ratchet)) {
    if (!seen.has(file)) {
      messages.push(
        `error: ratcheted file ${file} no longer exists; remove it from APP_TYPE_RATCHET.`,
      );
    }
  }
  if (messages.length) return { ok: false, messages };
  return {
    ok: true,
    messages: [
      "AppType match arms: only in adapters, allowed files and ratcheted files",
    ],
  };
}

export const GUARDS = {
  "block-on": checkBlockOn,
  "request-body-limit": checkRequestBodyLimit,
  "shared-file-writes": checkSharedFileWrites,
  "app-type-matches": checkAppTypeMatches,
};

export function main(argv) {
  const rootFlag = argv.indexOf("--root");
  const root = rootFlag >= 0 ? path.resolve(argv[rootFlag + 1]) : defaultRoot;
  const names = argv.filter(
    (a, i) => !a.startsWith("--") && argv[i - 1] !== "--root",
  );
  const selected =
    names.length === 0 || names.includes("all") ? Object.keys(GUARDS) : names;
  let ok = true;
  for (const name of selected) {
    const guard = GUARDS[name];
    if (!guard) {
      console.error(
        `unknown guard "${name}"; one of: ${Object.keys(GUARDS).join(", ")}, all`,
      );
      return 2;
    }
    const result = guard(root);
    for (const line of result.messages) {
      (result.ok ? console.log : console.error)(line);
    }
    ok &&= result.ok;
  }
  return ok ? 0 : 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  process.exit(main(process.argv.slice(2)));
}
