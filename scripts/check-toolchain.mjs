#!/usr/bin/env node
// CCS-804: one Node version and one pnpm version across the repo.
//
// - `.nvmrc` holds the Node major; `package.json#engines.node` must accept it.
// - `package.json#packageManager` pins pnpm; workflows must not pin another.
// - Every `actions/setup-node` step reads `node-version-file: .nvmrc`
//   (no literal `node-version:`), so all workflows use the same Node.
//
// Rust and release tooling (CCS-918, CCS-919, CCS-921, CCS-1042, CCS-1417):
//
// - Rust comes from `rust-toolchain.toml` only: no `dtolnay/rust-toolchain`
//   and no literal `toolchain:` input in workflows.
// - `src-tauri/Cargo.toml#rust-version` equals the pinned channel, and the
//   "Rust X+" requirement in the READMEs and CONTRIBUTING.md matches it.
// - Every tool a workflow installs is pinned: `cargo install` with
//   `--locked` and `--version` (or `--git` with `--rev`), no `brew install`,
//   no `npx --yes` (which runs whatever version is newest).
// - Secrets never appear inside `run:` scripts; they go through `env:`.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/** Lines (0-based) that belong to the body of a `run:` script. */
export function runBodyLines(lines) {
  const body = new Set();
  for (let i = 0; i < lines.length; i++) {
    const m = /^(\s*(?:-\s+)?)run:\s*(.*)$/.exec(lines[i]);
    if (!m) continue;
    const keyIndent = m[1].length;
    const rest = m[2].trim();
    if (rest && !/^[|>][-+0-9]*(\s+#.*)?$/.test(rest)) {
      body.add(i);
      continue;
    }
    for (let j = i + 1; j < lines.length; j++) {
      if (lines[j].trim() === "") continue;
      const indent = lines[j].length - lines[j].trimStart().length;
      if (indent <= keyIndent) break;
      body.add(j);
    }
  }
  return body;
}

/** Problems in one workflow (or composite action) file. */
export function checkWorkflow(name, text) {
  const errors = [];
  const lines = text.split("\n");
  const runLines = runBodyLines(lines);
  lines.forEach((line, i) => {
    const where = `${name}:${i + 1}`;
    if (/^\s*#/.test(line)) return;
    if (/^\s*node-version:/.test(line)) {
      errors.push(
        `${where}: use "node-version-file: .nvmrc" instead of a literal node-version`,
      );
    }
    const file = /^\s*node-version-file:\s*(\S+)/.exec(line);
    if (file && file[1].replace(/['"]/g, "") !== ".nvmrc") {
      errors.push(`${where}: node-version-file must be .nvmrc`);
    }
    if (/corepack prepare pnpm@/.test(line)) {
      errors.push(
        `${where}: use "corepack install" (reads packageManager) instead of a pinned pnpm`,
      );
    }
    if (/uses:\s*pnpm\/action-setup@/.test(line)) {
      // The step's `with:` block must not pin a pnpm version.
      for (let j = i + 1; j < lines.length && j < i + 6; j++) {
        if (/^\s*-\s/.test(lines[j])) break;
        if (/^\s*version:/.test(lines[j])) {
          errors.push(
            `${name}:${j + 1}: pnpm/action-setup must take the version from packageManager`,
          );
        }
      }
    }
    if (/uses:\s*dtolnay\/rust-toolchain@/.test(line)) {
      errors.push(
        `${where}: install Rust with "rustup toolchain install" (rust-toolchain.toml), not dtolnay/rust-toolchain`,
      );
    }
    if (!runLines.has(i) && /^\s*toolchain:/.test(line)) {
      errors.push(
        `${where}: the Rust toolchain comes from rust-toolchain.toml, not a literal toolchain input`,
      );
    }
    if (/\bnpx\s+(?:--yes|-y)\b/.test(line)) {
      errors.push(
        `${where}: "npx --yes" runs an unpinned package; use the lockfile (pnpm exec / pnpm <script>)`,
      );
    }
    if (/\bbrew\s+install\b/.test(line)) {
      errors.push(
        `${where}: "brew install" cannot pin a version; download a pinned release and check its hash`,
      );
    }
    for (const m of line.matchAll(/\bcargo\s+install\b([^;&|]*)/g)) {
      const args = m[1];
      if (!/--locked\b/.test(args)) {
        errors.push(`${where}: cargo install needs --locked`);
      }
      // `--rev "$NAME"` counts when the file pins NAME to a full sha.
      const revVar = /--rev\s+"?\$\{?(\w+)/.exec(args)?.[1];
      const revPinned =
        /--rev\s+[0-9a-f]{40}\b/.test(args) ||
        (revVar &&
          new RegExp(`^\\s*${revVar}:\\s*["']?[0-9a-f]{40}\\b`, "m").test(
            text,
          ));
      if (
        /--git\b/.test(args)
          ? !revPinned
          : !/--version\s+\S+|\s[\w-]+@\d/.test(args)
      ) {
        errors.push(
          `${where}: cargo install needs --version (or --git with --rev <full sha>)`,
        );
      }
    }
    if (runLines.has(i) && /\$\{\{\s*secrets\./.test(line)) {
      errors.push(
        `${where}: pass secrets to run: scripts through env:, not \${{ secrets.* }}`,
      );
    }
  });
  return errors;
}

/** `X.Y` of a toolchain channel or rust-version (`1.95`, `1.95.0`). */
export function majorMinor(v) {
  const m = /^(\d+)\.(\d+)(?:\.\d+)?$/.exec(String(v ?? "").trim());
  return m ? `${m[1]}.${m[2]}` : null;
}

/** Rust version declarations that disagree with rust-toolchain.toml. */
export function checkRustVersions({ toolchainToml, cargoToml, docs }) {
  const errors = [];
  const channel = /^\s*channel\s*=\s*"([^"]+)"/m.exec(toolchainToml)?.[1];
  const pinned = majorMinor(channel);
  if (!pinned) {
    errors.push(
      `rust-toolchain.toml must pin a numbered channel, got "${channel}"`,
    );
    return errors;
  }
  const declared = /^\s*rust-version\s*=\s*"([^"]+)"/m.exec(cargoToml)?.[1];
  if (majorMinor(declared) !== pinned) {
    errors.push(
      `src-tauri/Cargo.toml rust-version (${declared}) must equal the pinned toolchain ${pinned} (the MSRV is the version CI builds with)`,
    );
  }
  for (const [file, text] of Object.entries(docs)) {
    for (const m of text.matchAll(/Rust (\d+\.\d+)\+/g)) {
      if (m[1] !== pinned) {
        errors.push(
          `${file}: says "Rust ${m[1]}+", the pinned toolchain is ${pinned}`,
        );
      }
    }
  }
  return errors;
}

/**
 * CCS-1424: Node and pnpm versions in the READMEs (`Node.js 22.12+`,
 * `pnpm 10+`) must match package.json#engines.node and packageManager.
 * Every README must state both.
 */
export function checkNodePnpmVersions({ enginesNode, pnpmMajor, docs }) {
  const errors = [];
  const node = /^>=\s*(\d+(?:\.\d+)?)/.exec(enginesNode ?? "")?.[1];
  const nodeMM = node && (node.includes(".") ? node : `${node}.0`);
  for (const [file, text] of Object.entries(docs)) {
    const nodes = [...text.matchAll(/Node(?:\.js)? (\d+(?:\.\d+)?)\+/g)];
    const pnpms = [...text.matchAll(/pnpm (\d+)\+/g)];
    if (/^README/.test(file) && (nodes.length === 0 || pnpms.length === 0)) {
      errors.push(
        `${file}: state the Node.js and pnpm versions ("Node.js ${node}+", "pnpm ${pnpmMajor}+")`,
      );
    }
    for (const m of nodes) {
      const v = m[1].includes(".") ? m[1] : `${m[1]}.0`;
      if (nodeMM && v !== nodeMM) {
        errors.push(
          `${file}: says "Node.js ${m[1]}+", package.json#engines.node is ${enginesNode}`,
        );
      }
    }
    for (const m of pnpms) {
      if (pnpmMajor && m[1] !== String(pnpmMajor)) {
        errors.push(
          `${file}: says "pnpm ${m[1]}+", package.json#packageManager pins pnpm ${pnpmMajor}`,
        );
      }
    }
  }
  return errors;
}

function listWorkflowFiles() {
  const files = [];
  const wfDir = path.join(root, ".github", "workflows");
  for (const f of fs.readdirSync(wfDir)) {
    if (/\.ya?ml$/.test(f)) files.push([f, path.join(wfDir, f)]);
  }
  const actionsDir = path.join(root, ".github", "actions");
  if (fs.existsSync(actionsDir)) {
    for (const dir of fs.readdirSync(actionsDir)) {
      for (const f of ["action.yml", "action.yaml"]) {
        const p = path.join(actionsDir, dir, f);
        if (fs.existsSync(p)) files.push([`actions/${dir}/${f}`, p]);
      }
    }
  }
  return files;
}

function main() {
  const errors = [];

  const nvmrc = fs.readFileSync(path.join(root, ".nvmrc"), "utf8").trim();
  if (!/^\d+$/.test(nvmrc)) {
    errors.push(`.nvmrc must contain a Node major version, got "${nvmrc}"`);
  }

  const pkg = JSON.parse(
    fs.readFileSync(path.join(root, "package.json"), "utf8"),
  );
  const pm = pkg.packageManager ?? "";
  const pmMatch = /^pnpm@(\d+)\.\d+\.\d+/.exec(pm);
  if (!pmMatch) {
    errors.push(`package.json#packageManager must pin pnpm, got "${pm}"`);
  }
  const enginesNode = pkg.engines?.node ?? "";
  const enginesMin = /^>=\s*(\d+)/.exec(enginesNode);
  if (!enginesMin) {
    errors.push(
      `package.json#engines.node must be ">=<version>", got "${enginesNode}"`,
    );
  } else if (Number(enginesMin[1]) !== Number(nvmrc)) {
    errors.push(
      `package.json#engines.node (${enginesNode}) and .nvmrc (${nvmrc}) disagree on the Node major`,
    );
  }
  if (pmMatch && !String(pkg.engines?.pnpm ?? "").includes(pmMatch[1])) {
    errors.push(
      `package.json#engines.pnpm must accept pnpm ${pmMatch[1]} (packageManager ${pm})`,
    );
  }

  for (const [name, file] of listWorkflowFiles()) {
    errors.push(...checkWorkflow(name, fs.readFileSync(file, "utf8")));
  }

  const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
  const docs = {};
  for (const f of fs.readdirSync(root)) {
    if (/^README.*\.md$/.test(f) || f === "CONTRIBUTING.md") docs[f] = read(f);
  }
  errors.push(
    ...checkRustVersions({
      toolchainToml: read("rust-toolchain.toml"),
      cargoToml: read("src-tauri/Cargo.toml"),
      docs,
    }),
  );
  errors.push(
    ...checkNodePnpmVersions({
      enginesNode,
      pnpmMajor: pmMatch?.[1],
      docs,
    }),
  );

  if (errors.length) {
    console.error("Toolchain declarations are inconsistent:");
    for (const e of errors) console.error(`  - ${e}`);
    process.exit(1);
  }
  console.log(`Toolchain OK: Node ${nvmrc}, ${pm}`);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
