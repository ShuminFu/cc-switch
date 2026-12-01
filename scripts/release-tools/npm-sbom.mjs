#!/usr/bin/env node
// REL-03: CycloneDX 1.5 SBOM of the npm packages that ship in the app (the
// production dependency tree from pnpm, with licenses).
//
//   node scripts/release-tools/npm-sbom.mjs --out sbom/cc-switch-v3.18.0-npm.cdx.json
//
// Built from `pnpm list --prod --depth Infinity --json` and `pnpm licenses
// list --prod --json`, so it describes exactly what pnpm installed from the
// lockfile, without another SBOM tool in the release path.
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

const root = path.resolve(
  path.dirname(url.fileURLToPath(import.meta.url)),
  "../..",
);

export function purl(name, version) {
  const [scope, bare] = name.startsWith("@") ? name.split("/") : [null, name];
  const ns = scope ? `${encodeURIComponent(scope)}/` : "";
  return `pkg:npm/${ns}${encodeURIComponent(bare)}@${encodeURIComponent(version)}`;
}

/** Map "name@version" → SPDX license id from `pnpm licenses list --json`. */
export function licenseIndex(licensesJson) {
  const index = new Map();
  for (const [license, pkgs] of Object.entries(licensesJson ?? {})) {
    for (const p of pkgs) {
      for (const v of p.versions ?? [])
        index.set(`${p.name}@${v}`, p.license ?? license);
    }
  }
  return index;
}

/**
 * Build the BOM. `listJson` is pnpm's `list --json` output (an array with
 * one project), `licensesJson` its `licenses list --json` output.
 */
export function buildBom({
  listJson,
  licensesJson,
  timestamp = new Date().toISOString(),
  serial,
}) {
  const project = listJson[0];
  const licenses = licenseIndex(licensesJson);
  const components = new Map();
  const edges = new Map();
  const rootRef = purl(project.name, project.version);

  function visit(parentRef, deps) {
    const children = new Set(edges.get(parentRef) ?? []);
    for (const [name, info] of Object.entries(deps ?? {})) {
      if (!info.version || info.version.startsWith("link:")) continue;
      const ref = purl(name, info.version);
      children.add(ref);
      if (!components.has(ref)) {
        const [group, bare] = name.startsWith("@")
          ? name.split("/")
          : [undefined, name];
        const license = licenses.get(`${name}@${info.version}`);
        components.set(ref, {
          type: "library",
          "bom-ref": ref,
          ...(group ? { group } : {}),
          name: bare,
          version: info.version,
          purl: ref,
          ...(license && license !== "Unknown"
            ? {
                licenses: [
                  /^[A-Za-z0-9.+-]+$/.test(license)
                    ? { license: { id: license } }
                    : { expression: license },
                ],
              }
            : {}),
          ...(info.resolved
            ? {
                externalReferences: [
                  { type: "distribution", url: info.resolved },
                ],
              }
            : {}),
        });
        visit(ref, info.dependencies);
      } else if (info.dependencies) {
        visit(ref, info.dependencies);
      }
    }
    edges.set(parentRef, [...children].sort());
  }
  visit(rootRef, project.dependencies);

  return {
    bomFormat: "CycloneDX",
    specVersion: "1.5",
    serialNumber: `urn:uuid:${serial ?? crypto.randomUUID()}`,
    version: 1,
    metadata: {
      timestamp,
      tools: [{ name: "cc-switch scripts/release-tools/npm-sbom.mjs" }],
      component: {
        type: "application",
        "bom-ref": rootRef,
        name: project.name,
        version: project.version,
        purl: rootRef,
      },
    },
    components: [...components.values()].sort((a, b) =>
      a["bom-ref"].localeCompare(b["bom-ref"]),
    ),
    dependencies: [...edges.entries()]
      .map(([ref, dependsOn]) => ({ ref, dependsOn }))
      .sort((a, b) => a.ref.localeCompare(b.ref)),
  };
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)
) {
  const i = process.argv.indexOf("--out");
  const out = i > 0 ? process.argv[i + 1] : "npm.cdx.json";
  const run = (args) =>
    JSON.parse(
      execFileSync("pnpm", args, {
        cwd: root,
        encoding: "utf8",
        maxBuffer: 256 * 1024 * 1024,
        shell: process.platform === "win32",
      }),
    );
  const bom = buildBom({
    listJson: run(["list", "--prod", "--depth", "Infinity", "--json"]),
    licensesJson: run(["licenses", "list", "--prod", "--json"]),
  });
  fs.mkdirSync(path.dirname(path.resolve(out)), { recursive: true });
  fs.writeFileSync(out, `${JSON.stringify(bom, null, 2)}\n`);
  console.log(`${out}: ${bom.components.length} npm components`);
}
