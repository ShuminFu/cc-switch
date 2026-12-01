/**
 * CA-02: check a signed catalog the way the app will (services/catalog.rs):
 * the minisign signature against the updater key, the document format, the
 * preset/plugin shape and that its version beats the bundled copy (the app
 * ignores an older remote catalog). Run before every upload so a catalog
 * signed with the wrong key, or one the app would reject, never ships.
 *
 * `tamperCache` / `restoreCache` support the manual fallback check: corrupt
 * the cached copy in ~/.cc-switch/catalog/, restart the app, see "bundled".
 */
import fs from "node:fs";
import path from "node:path";
import { verify } from "./minisign.mjs";

export const CATALOG_FORMAT = "cc-switch-catalog";

/** Same rules as `catalog::parse`; returns a list of problems. */
export function validateCatalog(doc) {
  const problems = [];
  if (!doc || typeof doc !== "object") return ["catalog is not a JSON object"];
  if (doc.format !== CATALOG_FORMAT) {
    problems.push(`unexpected format "${doc.format}"`);
  }
  if (!Number.isInteger(doc.version) || doc.version < 0) {
    problems.push("version must be a non-negative integer");
  }
  for (const [app, list] of Object.entries(doc.presets ?? {})) {
    if (!Array.isArray(list)) {
      problems.push(`presets.${app} must be a list`);
      continue;
    }
    list.forEach((p, i) => {
      const named = typeof p?.name === "string" && p.name.trim() !== "";
      const config =
        p?.settingsConfig !== null &&
        typeof p?.settingsConfig === "object" &&
        !Array.isArray(p.settingsConfig);
      if (!named || !config) {
        problems.push(
          `presets.${app}[${i}] needs a name and a settingsConfig object`,
        );
      }
    });
  }
  for (const plugin of doc.plugins ?? []) {
    if (
      !plugin?.id ||
      !plugin?.name?.trim?.() ||
      !String(plugin?.url ?? "").startsWith("https://")
    ) {
      problems.push(
        `plugins: entry "${plugin?.id}" needs an id, a name and an https URL`,
      );
    }
  }
  return problems;
}

/**
 * Verify `data` (+ `signature`, the `.sig` contents) with `pubkey`, then
 * validate it and compare with `bundledVersion`. Returns
 * `{ ok, problems, catalog, presetCount }`.
 */
export function checkCatalog({ data, signature, pubkey, bundledVersion = 0 }) {
  const problems = [];
  const sig = verify(data, signature, pubkey);
  if (!sig.ok) problems.push(`signature: ${sig.reason}`);
  let doc = null;
  try {
    doc = JSON.parse(Buffer.from(data).toString("utf8"));
  } catch (e) {
    problems.push(`not JSON: ${e.message}`);
  }
  if (doc) {
    problems.push(...validateCatalog(doc));
    if (Number.isInteger(doc.version) && doc.version < bundledVersion) {
      problems.push(
        `version ${doc.version} is older than the bundled ${bundledVersion}; the app would keep the bundled copy`,
      );
    }
  }
  const presetCount = Object.values(doc?.presets ?? {}).reduce(
    (n, l) => n + (Array.isArray(l) ? l.length : 0),
    0,
  );
  return { ok: problems.length === 0, problems, catalog: doc, presetCount };
}

/** Corrupt the cached catalog (keeps a backup next to it). */
export function tamperCache(dir) {
  const file = path.join(dir, "catalog.json");
  const backup = `${file}.ca02-backup`;
  if (!fs.existsSync(file)) throw new Error(`${file} does not exist`);
  if (!fs.existsSync(backup)) fs.copyFileSync(file, backup);
  const doc = fs.readFileSync(file, "utf8");
  fs.writeFileSync(
    file,
    doc.replace(/"generatedAt"\s*:\s*"/, '"generatedAt": "X'),
  );
  if (fs.readFileSync(file, "utf8") === doc) fs.appendFileSync(file, " ");
  return { file, backup };
}

/** Undo `tamperCache`. */
export function restoreCache(dir) {
  const file = path.join(dir, "catalog.json");
  const backup = `${file}.ca02-backup`;
  if (!fs.existsSync(backup)) throw new Error(`no backup at ${backup}`);
  fs.renameSync(backup, file);
  return { file };
}
