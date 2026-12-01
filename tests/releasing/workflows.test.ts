import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * REL-01 / REL-02 / REL-06: invariants of the GitHub workflows that a
 * careless edit could quietly undo. (actionlint and zizmor run in CI as
 * well; these are the project-specific rules.)
 */
const dir = path.resolve(".github/workflows");
const workflows = Object.fromEntries(
  fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".yml"))
    .map((f) => [f, fs.readFileSync(path.join(dir, f), "utf8")]),
);

/** `jobs:` children: name → text of the job. */
function jobs(text: string): Record<string, string> {
  const body = text.slice(text.indexOf("\njobs:\n") + 7);
  const parts = body.split(/^ {2}(?=[\w-]+:\s*$)/m).filter((p) => p.trim());
  return Object.fromEntries(parts.map((p) => [p.split(":")[0], p]));
}

describe("workflows", () => {
  it("pin every third-party action to a full commit SHA", () => {
    const unpinned: string[] = [];
    for (const [file, text] of Object.entries(workflows)) {
      for (const m of text.matchAll(/^\s*-?\s*uses:\s*(\S+)/gm)) {
        const ref = m[1];
        if (ref.startsWith("./")) continue;
        if (!/^[\w.-]+\/[\w.-]+(\/[\w./-]+)?@[0-9a-f]{40}$/.test(ref)) {
          unpinned.push(`${file}: ${ref}`);
        }
      }
    }
    expect(unpinned).toEqual([]);
  });

  it("are read-only by default", () => {
    for (const [file, text] of Object.entries(workflows)) {
      expect(text, file).toMatch(/^permissions:\n {2}(contents: read|issues: write)\n/m);
      expect(text, file).not.toMatch(/^permissions:\s*write-all/m);
    }
  });

  it("give every job a timeout", () => {
    const missing: string[] = [];
    for (const [file, text] of Object.entries(workflows)) {
      for (const [name, job] of Object.entries(jobs(text))) {
        if (!/^\s{4}timeout-minutes:\s*\d+/m.test(job)) missing.push(`${file}:${name}`);
      }
    }
    // the bot / housekeeping workflows are bounded by their actions
    expect(missing.filter((j) => !/^(claude|labeler|stale)\.yml/.test(j))).toEqual([]);
  });

  it("checkouts never persist the token", () => {
    for (const [file, text] of Object.entries(workflows)) {
      const checkouts = [...text.matchAll(/uses: actions\/checkout@[^\n]+\n((?:\s{8,}.*\n)*)/g)];
      for (const c of checkouts) {
        expect(c[1], file).toMatch(/persist-credentials: false/);
      }
    }
  });

  it("use the Rust toolchain pinned in rust-toolchain.toml", () => {
    const channel = fs
      .readFileSync("rust-toolchain.toml", "utf8")
      .match(/channel\s*=\s*"([^"]+)"/)![1];
    for (const [file, text] of Object.entries(workflows)) {
      for (const m of text.matchAll(/dtolnay\/rust-toolchain@\S+[^\n]*\n\s+with:\n(?:\s+#.*\n)?\s+toolchain:\s*"([^"]+)"/g)) {
        expect(m[1], file).toBe(channel);
      }
      expect(text, file).not.toMatch(/rust-toolchain@(stable|nightly)/);
    }
  });
});

describe("REL-01: CI cannot hang on macOS", () => {
  const ci = workflows["ci.yml"];
  const mac = workflows["ci-macos.yml"];

  it("PR checks run no macOS job", () => {
    expect(ci).not.toMatch(/runs-on: macos|os: \[[^\]]*macos/);
  });

  it("cancels superseded runs only for pull requests", () => {
    expect(ci).toMatch(
      /cancel-in-progress: \$\{\{ github\.event_name == 'pull_request' \}\}/,
    );
  });

  it("macOS uses a pinned image, runs on main / nightly / label, and has a queue watchdog", () => {
    expect(mac).toMatch(/runs-on: macos-14/);
    expect(mac).not.toMatch(/macos-latest/);
    expect(mac).toMatch(/branches: \[main\]/);
    expect(mac).toMatch(/cron:/);
    expect(mac).toMatch(/ci:macos/);
    expect(mac).toMatch(/runner-watchdog:/);
    expect(mac).toMatch(/MACOS_QUEUE_LIMIT_MINUTES/);
  });

  it("frontend 20 min, backend 45 min", () => {
    expect(jobs(ci).frontend).toMatch(/timeout-minutes: 20/);
    expect(jobs(ci).backend).toMatch(/timeout-minutes: 45/);
  });
});

describe("REL-02: release workflow secret handling", () => {
  const release = workflows["release.yml"];

  it("never splices a secret into a script", () => {
    const runBlocks = [...release.matchAll(/run: \|\n((?:\s{10,}.*\n|\s*\n)*)/g)].map(
      (m) => m[1],
    );
    expect(runBlocks.length).toBeGreaterThan(5);
    for (const block of runBlocks) expect(block).not.toMatch(/\$\{\{\s*secrets\./);
  });

  it("does not print any part of the signing key", () => {
    expect(release).not.toMatch(/head -c/);
    expect(release).not.toMatch(/前10个字符|first 10/i);
  });

  it("only the publish job can write", () => {
    const writers = Object.entries(jobs(release))
      .filter(([, job]) => /contents: write/.test(job))
      .map(([name]) => name);
    expect(writers).toEqual(["publish"]);
  });
});

describe("DOC-04: check:all mirrors CI", () => {
  it("runs the frontend tests the way CI does (with coverage)", () => {
    const checkAll = fs.readFileSync("scripts/check-all.mjs", "utf8");
    expect(workflows["ci.yml"]).toMatch(/pnpm test:coverage/);
    expect(checkAll).toMatch(/"test:coverage"/);
    expect(checkAll).not.toMatch(/"test:unit"/);
  });
});

describe("REL-04: debug symbols", () => {
  const release = workflows["release.yml"];

  it("publishes split Linux debug info and bundles the stripped binary", () => {
    expect(release).toMatch(/pnpm tauri build --no-bundle/);
    expect(release).toMatch(/objcopy --only-keep-debug/);
    expect(release).toMatch(/objcopy --add-gnu-debuglink=cc-switch\.debug/);
    expect(release).toMatch(/pnpm tauri bundle --bundles appimage,deb,rpm/);
    expect(release).toMatch(/-Linux-\$\{ARCH\}-debug\.tar\.gz/);
    // the split happens before bundling
    expect(release.indexOf("--only-keep-debug")).toBeLessThan(
      release.indexOf("pnpm tauri bundle"),
    );
  });

  it("documents every symbol asset", () => {
    const doc = fs.readFileSync("docs/releasing.md", "utf8");
    for (const asset of ["-pdb.zip", "-macOS-dSYM.zip", "-debug.tar.gz"]) {
      expect(doc).toContain(asset);
    }
  });
});

describe("REL-06: supply-chain checks", () => {
  it("cargo deny checks sources and npm audit runs in CI", () => {
    expect(workflows["ci.yml"]).toMatch(/check advisories licenses bans sources/);
    expect(workflows["ci.yml"]).toMatch(/pnpm audit --prod --audit-level high/);
    const deny = fs.readFileSync("src-tauri/deny.toml", "utf8");
    expect(deny).toMatch(/\[sources\][\s\S]*unknown-registry = "deny"/);
    expect(deny).toMatch(/unknown-git = "deny"/);
    expect(deny).toMatch(/unmaintained = "all"/);
  });

  it("package.json pins the package manager and engines", () => {
    const pkg = JSON.parse(fs.readFileSync("package.json", "utf8"));
    expect(pkg.packageManager).toMatch(/^pnpm@\d+\.\d+\.\d+$/);
    expect(pkg.engines.node).toBeTruthy();
  });

  it("dependabot groups security, patch, minor and major updates separately", () => {
    const dep = fs.readFileSync(".github/dependabot.yml", "utf8");
    for (const group of ["security", "patch", "minor", "major"]) {
      expect(dep).toMatch(new RegExp(`-${group}:`));
    }
  });
});
