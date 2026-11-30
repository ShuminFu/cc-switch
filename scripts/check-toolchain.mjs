#!/usr/bin/env node
// CCS-804: one Node version and one pnpm version across the repo.
//
// - `.nvmrc` holds the Node major; `package.json#engines.node` must accept it.
// - `package.json#packageManager` pins pnpm; workflows must not pin another.
// - Every `actions/setup-node` step reads `node-version-file: .nvmrc`
//   (no literal `node-version:`), so all workflows use the same Node.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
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
  errors.push(`package.json#engines.node must be ">=<version>", got "${enginesNode}"`);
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

const wfDir = path.join(root, ".github", "workflows");
for (const name of fs.readdirSync(wfDir).filter((f) => /\.ya?ml$/.test(f))) {
  const lines = fs.readFileSync(path.join(wfDir, name), "utf8").split("\n");
  lines.forEach((line, i) => {
    const where = `${name}:${i + 1}`;
    if (/^\s*node-version:/.test(line)) {
      errors.push(`${where}: use "node-version-file: .nvmrc" instead of a literal node-version`);
    }
    const file = /^\s*node-version-file:\s*(\S+)/.exec(line);
    if (file && file[1].replace(/['"]/g, "") !== ".nvmrc") {
      errors.push(`${where}: node-version-file must be .nvmrc`);
    }
    if (/corepack prepare pnpm@/.test(line)) {
      errors.push(`${where}: use "corepack install" (reads packageManager) instead of a pinned pnpm`);
    }
    if (/uses:\s*pnpm\/action-setup@/.test(line)) {
      // The step's `with:` block must not pin a pnpm version.
      for (let j = i + 1; j < lines.length && j < i + 6; j++) {
        if (/^\s*-\s/.test(lines[j])) break;
        if (/^\s*version:/.test(lines[j])) {
          errors.push(`${name}:${j + 1}: pnpm/action-setup must take the version from packageManager`);
        }
      }
    }
  });
}

if (errors.length) {
  console.error("Toolchain declarations are inconsistent:");
  for (const e of errors) console.error(`  - ${e}`);
  process.exit(1);
}
console.log(`Toolchain OK: Node ${nvmrc}, ${pm}`);
