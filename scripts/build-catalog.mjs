#!/usr/bin/env node
/**
 * Build catalog.json for the signed remote catalog (FEAT-08).
 *
 *   node scripts/build-catalog.mjs [--out dist/catalog.json]
 *
 * - presets: catalog/presets.json (keys starting with "_" are ignored)
 * - pricing: src-tauri/src/resources/model_pricing.json, plus new models from
 *   models.dev (MODELS_DEV_JSON=<file> uses a local copy instead of the API).
 * The version is a UTC timestamp (YYYYMMDDHHmm) so newer builds always win.
 * Sign the output with `tauri signer sign` (see .github/workflows/catalog.yml).
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const outArg = process.argv.indexOf("--out");
const out = path.resolve(
  outArg > 0 ? process.argv[outArg + 1] : path.join(root, "dist/catalog.json"),
);

const readJson = (p) => JSON.parse(fs.readFileSync(p, "utf8"));

function presets() {
  const raw = readJson(path.join(root, "catalog/presets.json"));
  const result = {};
  for (const [app, list] of Object.entries(raw)) {
    if (app.startsWith("_")) continue;
    if (!Array.isArray(list)) throw new Error(`presets.${app} must be a list`);
    for (const p of list) {
      if (!p?.name || typeof p.settingsConfig !== "object") {
        throw new Error(`presets.${app}: each preset needs name + settingsConfig`);
      }
    }
    if (list.length) result[app] = list;
  }
  return result;
}

const price = (n) => (n == null ? "0" : String(Number(n)));

async function modelsDevPricing() {
  let data;
  if (process.env.MODELS_DEV_JSON) {
    data = readJson(process.env.MODELS_DEV_JSON);
  } else {
    const res = await fetch("https://models.dev/api.json");
    if (!res.ok) throw new Error(`models.dev: HTTP ${res.status}`);
    data = await res.json();
  }
  const rows = [];
  for (const provider of Object.values(data)) {
    for (const [id, model] of Object.entries(provider?.models ?? {})) {
      const cost = model?.cost;
      if (!cost || cost.input == null || cost.output == null) continue;
      rows.push({
        model_id: id.toLowerCase(),
        display_name: model.name ?? id,
        input: price(cost.input),
        output: price(cost.output),
        cache_read: price(cost.cache_read),
        cache_creation: price(cost.cache_write),
      });
    }
  }
  return rows;
}

async function pricing() {
  const builtin = readJson(
    path.join(root, "src-tauri/src/resources/model_pricing.json"),
  ).map(({ group: _group, ...row }) => row);
  const seen = new Set(builtin.map((r) => r.model_id));
  let extra = [];
  try {
    extra = (await modelsDevPricing()).filter((r) => {
      if (seen.has(r.model_id)) return false;
      seen.add(r.model_id);
      return true;
    });
  } catch (error) {
    if (process.env.CATALOG_REQUIRE_MODELS_DEV) throw error;
    console.warn(`[catalog] models.dev unavailable, built-in pricing only: ${error.message}`);
  }
  return [...builtin, ...extra];
}

const now = new Date();
const version = Number(
  now.toISOString().replace(/[-:T]/g, "").slice(0, 12), // YYYYMMDDHHmm
);
const catalog = {
  format: "cc-switch-catalog",
  version,
  generatedAt: now.toISOString(),
  presets: presets(),
  pricing: await pricing(),
};
fs.mkdirSync(path.dirname(out), { recursive: true });
fs.writeFileSync(out, JSON.stringify(catalog, null, 2) + "\n");
console.log(
  `[catalog] wrote ${out}: v${version}, ${catalog.pricing.length} price rows, ` +
    `${Object.values(catalog.presets).flat().length} presets`,
);
