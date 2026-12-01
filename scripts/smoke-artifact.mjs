#!/usr/bin/env node
// Runs the packaged app binary of each release artifact in CLI mode
// (CCS-1408), so every release leg tests what it ships (LTO, stripped,
// bundled) and not only the debug build the e2e suite drives.
//
//   node scripts/smoke-artifact.mjs <bundle dir or artifact>...
//
// Every argument is a bundle directory (searched recursively) or a single
// artifact. Supported: `.app` bundles (macOS), `.msi` (extracted with an
// administrative install), `.deb` (`dpkg-deb -x`), `.AppImage`
// (`--appimage-extract`) and plain executables. Paths that do not exist are
// skipped; finding no artifact at all is an error.
//
// For each binary: `--version` must print `cc-switch <package.json version>`
// and `status` must exit 0 against a throw-away home.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const BINARY = "cc-switch";

/** Kind of artifact at `p`, or null. */
export function artifactKind(p, stat = fs.statSync(p)) {
  const name = path.basename(p);
  if (stat.isDirectory()) return name.endsWith(".app") ? "app" : null;
  if (/\.msi$/i.test(name)) return "msi";
  if (/\.deb$/i.test(name)) return "deb";
  if (/\.AppImage$/i.test(name)) return "appimage";
  if (name === BINARY || name === `${BINARY}.exe`) return "exe";
  return null;
}

/** Artifacts under each path (recursively for directories). */
export function findArtifacts(paths) {
  const found = [];
  const visit = (p) => {
    if (!fs.existsSync(p)) return;
    const stat = fs.statSync(p);
    const kind = artifactKind(p, stat);
    if (kind) {
      found.push({ kind, path: p });
      return;
    }
    if (stat.isDirectory()) {
      for (const entry of fs.readdirSync(p).sort()) visit(path.join(p, entry));
    }
  };
  for (const p of paths) visit(path.resolve(p));
  return found;
}

/** First file named `cc-switch` / `cc-switch.exe` below `dir`. */
export function findBinary(dir) {
  const stack = [dir];
  while (stack.length) {
    const current = stack.shift();
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const full = path.join(current, entry.name);
      if (entry.isDirectory()) stack.push(full);
      else if (entry.name === BINARY || entry.name === `${BINARY}.exe`) {
        return full;
      }
    }
  }
  return null;
}

function run(cmd, args, options = {}) {
  const r = spawnSync(cmd, args, {
    encoding: "utf8",
    timeout: 120000,
    ...options,
  });
  if (r.error) throw r.error;
  return r;
}

/** The executable inside an artifact, extracted under `work` if needed. */
export function binaryOf(artifact, work) {
  switch (artifact.kind) {
    case "exe":
      return artifact.path;
    case "app":
      return path.join(artifact.path, "Contents", "MacOS", BINARY);
    case "deb": {
      const r = run("dpkg-deb", ["-x", artifact.path, work]);
      if (r.status !== 0) throw new Error(`dpkg-deb failed: ${r.stderr}`);
      return findBinary(work);
    }
    case "appimage": {
      fs.chmodSync(artifact.path, 0o755);
      const r = run(artifact.path, ["--appimage-extract"], { cwd: work });
      if (r.status !== 0)
        throw new Error(`--appimage-extract failed: ${r.stderr}`);
      return findBinary(path.join(work, "squashfs-root"));
    }
    case "msi": {
      // An administrative install only unpacks the files.
      const r = run("msiexec", [
        "/a",
        artifact.path,
        "/qn",
        `TARGETDIR=${work}`,
      ]);
      if (r.status !== 0) throw new Error(`msiexec /a failed (${r.status})`);
      return findBinary(work);
    }
    default:
      throw new Error(`unsupported artifact kind ${artifact.kind}`);
  }
}

/** Problems running `binary` in CLI mode; empty when it passes. */
export function checkBinary(binary, version, { home } = {}) {
  const problems = [];
  if (!binary || !fs.existsSync(binary)) {
    return [`no ${BINARY} binary found`];
  }
  const tmpHome =
    home ?? fs.mkdtempSync(path.join(os.tmpdir(), "cc-switch-smoke-"));
  const env = {
    ...process.env,
    HOME: tmpHome,
    USERPROFILE: tmpHome,
    CC_SWITCH_TEST_HOME: tmpHome,
    CC_SWITCH_DISABLE_KEYCHAIN: "1",
  };
  try {
    const v = run(binary, ["--version"], { env });
    const want = `cc-switch ${version}`;
    if (v.status !== 0) {
      problems.push(`--version exited ${v.status}: ${v.stderr.trim()}`);
    } else if (v.stdout.trim() !== want) {
      problems.push(
        `--version printed "${v.stdout.trim()}", expected "${want}"`,
      );
    }
    const s = run(binary, ["status"], { env });
    if (s.status !== 0) {
      problems.push(`status exited ${s.status}: ${s.stderr.trim()}`);
    } else if (!/proxy\s+(running|stopped)/.test(s.stdout)) {
      problems.push(`status printed no proxy line: ${s.stdout.trim()}`);
    }
  } finally {
    if (!home) fs.rmSync(tmpHome, { recursive: true, force: true });
  }
  return problems;
}

function main() {
  const args = process.argv.slice(2);
  if (!args.length) {
    console.error("usage: smoke-artifact.mjs <bundle dir or artifact>...");
    process.exit(2);
  }
  const { version } = JSON.parse(
    fs.readFileSync(path.join(root, "package.json"), "utf8"),
  );
  const artifacts = findArtifacts(args);
  if (!artifacts.length) {
    console.error(`no release artifact under ${args.join(", ")}`);
    process.exit(1);
  }
  let failed = false;
  for (const artifact of artifacts) {
    const work = fs.mkdtempSync(path.join(os.tmpdir(), "cc-switch-artifact-"));
    try {
      const binary = binaryOf(artifact, work);
      const problems = checkBinary(binary, version);
      if (problems.length) {
        failed = true;
        console.error(`FAIL ${artifact.path}\n  ${problems.join("\n  ")}`);
      } else {
        console.log(`ok   ${artifact.path} (${binary})`);
      }
    } catch (e) {
      failed = true;
      console.error(`FAIL ${artifact.path}: ${e.message}`);
    } finally {
      fs.rmSync(work, { recursive: true, force: true });
    }
  }
  process.exit(failed ? 1 : 0);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
