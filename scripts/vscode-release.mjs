#!/usr/bin/env node
/**
 * CA-05: VS Code extension release helper (integrations/vscode).
 *
 *   node scripts/vscode-release.mjs check                       # Marketplace / Open VSX readiness
 *   node scripts/vscode-release.mjs vsix-name                   # file name the package step writes
 *   node scripts/vscode-release.mjs publish --vsix FILE [--dry-run]
 *
 * `publish` publishes to the VS Code Marketplace when VSCE_PAT is set and to
 * Open VSX when OVSX_PAT is set, skipping a registry that already lists the
 * version (so re-running a release is harmless). Without tokens it only
 * reports what it would do.
 */
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  checkExtension,
  extensionId,
  publishPlan,
  vsixName,
} from "./lib/vscode-release.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const dir = path.join(root, "integrations/vscode");
const argv = process.argv.slice(2);
const opt = (n) => {
  const i = argv.indexOf(`--${n}`);
  return i >= 0 ? argv[i + 1] : undefined;
};

async function publishedVersions(pkg) {
  const out = { marketplace: [], "open-vsx": [] };
  try {
    const json = execFileSync(
      "npx",
      ["--yes", "@vscode/vsce@3", "show", extensionId(pkg), "--json"],
      { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] },
    );
    out.marketplace = (JSON.parse(json).versions ?? []).map((v) => v.version);
  } catch {
    // not published yet
  }
  try {
    const res = await fetch(
      `https://open-vsx.org/api/${pkg.publisher}/${pkg.name}`,
    );
    if (res.ok)
      out["open-vsx"] = Object.keys((await res.json()).allVersions ?? {});
  } catch {
    // not reachable or not published yet
  }
  return out;
}

const { problems, pkg } = checkExtension(dir);
switch (argv[0]) {
  case "check":
    for (const p of problems) console.error(`- ${p}`);
    console.log(
      problems.length
        ? "extension: NOT ready"
        : `extension: ready (${extensionId(pkg)}@${pkg.version})`,
    );
    process.exit(problems.length ? 1 : 0);
    break;
  case "vsix-name":
    console.log(vsixName(pkg));
    break;
  case "publish": {
    if (problems.length) {
      for (const p of problems) console.error(`- ${p}`);
      process.exit(1);
    }
    const vsix = opt("vsix") ?? vsixName(pkg);
    const tokens = {
      VSCE_PAT: Boolean(process.env.VSCE_PAT),
      OVSX_PAT: Boolean(process.env.OVSX_PAT),
    };
    const dry = argv.includes("--dry-run");
    const published =
      dry && !tokens.VSCE_PAT && !tokens.OVSX_PAT
        ? {}
        : await publishedVersions(pkg);
    for (const step of publishPlan(pkg, { tokens, published })) {
      console.log(`${step.id}: ${step.action} (${step.reason})`);
      if (step.action !== "publish" || dry) continue;
      const cmd = step.cmd.replace(vsixName(pkg), vsix).split(" ");
      execFileSync(cmd[0], cmd.slice(1), {
        stdio: "inherit",
        env: process.env, // vsce reads VSCE_PAT, ovsx reads OVSX_PAT
      });
    }
    break;
  }
  default:
    console.error("usage: vscode-release.mjs check|vsix-name|publish");
    process.exit(2);
}
