#!/usr/bin/env node
// Check that every updater endpoint this repository serves returns the
// release that was just promoted (sync-r2.yml "Verify updater endpoints",
// CCS-027).
//
// tauri-plugin-updater stops at the first endpoint whose response parses, so a
// stale-but-valid manifest on dl.ccswitch.io hides the release from every
// installed client. The run fails when any checked endpoint still serves
// another version after the retries.
//
//   node scripts/ci/check-updater-endpoints.mjs <tag> [tauri.conf.json]
//
// Environment:
//   OWNED_PREFIXES  space-separated URL prefixes this run is responsible for
//                   (default: https://dl.ccswitch.io/ and
//                   https://github.com/$GITHUB_REPOSITORY/). Other endpoints,
//                   such as the upstream repository's from a fork, are skipped.
//   ATTEMPTS, DELAY_SECONDS  retry budget per endpoint (default 6 x 20 s, for
//                   the 300 s edge cache on the manifests).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** -1 / 0 / 1 for dotted numeric versions; pre-release suffixes sort lower. */
export function compareVersions(a, b) {
  const parse = (v) => {
    const [core, pre = ""] = String(v).replace(/^v/, "").split("-", 2);
    return {
      nums: core.split(".").map((n) => Number.parseInt(n, 10) || 0),
      pre,
    };
  };
  const x = parse(a);
  const y = parse(b);
  for (let i = 0; i < Math.max(x.nums.length, y.nums.length); i++) {
    const d = (x.nums[i] ?? 0) - (y.nums[i] ?? 0);
    if (d !== 0) return d < 0 ? -1 : 1;
  }
  if (x.pre === y.pre) return 0;
  if (!x.pre) return 1;
  if (!y.pre) return -1;
  return x.pre < y.pre ? -1 : 1;
}

/**
 * Checks each owned endpoint. `fetchVersion(url)` resolves to the manifest's
 * `version` (or throws). Returns `{ ok, lines }`.
 */
export async function checkEndpoints({
  endpoints,
  tag,
  ownedPrefixes,
  fetchVersion,
  attempts = 6,
  delayMs = 20_000,
  sleep = (ms) => new Promise((r) => setTimeout(r, ms)),
}) {
  const want = tag.replace(/^v/, "");
  const lines = [];
  let ok = true;
  let checked = 0;
  for (const endpoint of endpoints) {
    if (!ownedPrefixes.some((p) => endpoint.startsWith(p))) {
      lines.push(`skip ${endpoint} (not served by this repository)`);
      continue;
    }
    checked++;
    let got = null;
    let error = null;
    for (let i = 1; i <= attempts; i++) {
      try {
        got = await fetchVersion(endpoint);
        error = null;
      } catch (e) {
        got = null;
        error = e instanceof Error ? e.message : String(e);
      }
      if (got != null && compareVersions(got, want) === 0) break;
      if (i < attempts) await sleep(delayMs);
    }
    if (got != null && compareVersions(got, want) === 0) {
      lines.push(`ok   ${endpoint} serves ${want}`);
    } else {
      ok = false;
      const what =
        got == null
          ? `no parsable manifest (${error ?? "empty"})`
          : compareVersions(got, want) < 0
            ? `older version ${got}`
            : `different version ${got}`;
      lines.push(`FAIL ${endpoint} serves ${what}, expected ${want}`);
    }
  }
  if (checked === 0) {
    ok = false;
    lines.push("FAIL no updater endpoint is served by this repository");
  }
  return { ok, lines };
}

async function main(argv) {
  const [tag, confPath = "src-tauri/tauri.conf.json"] = argv;
  if (!tag) {
    console.error("usage: check-updater-endpoints.mjs <tag> [tauri.conf.json]");
    process.exit(2);
  }
  const conf = JSON.parse(fs.readFileSync(confPath, "utf8"));
  const endpoints = conf?.plugins?.updater?.endpoints ?? [];
  const repo = process.env.GITHUB_REPOSITORY ?? "";
  const ownedPrefixes = (
    process.env.OWNED_PREFIXES ??
    `https://dl.ccswitch.io/ https://github.com/${repo}/`
  )
    .split(/\s+/)
    .filter(Boolean);
  const fetchVersion = async (url) => {
    const sep = url.includes("?") ? "&" : "?";
    const res = await fetch(`${url}${sep}ts=${Date.now()}`, {
      headers: { "cache-control": "no-cache" },
      redirect: "follow",
    });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const body = await res.json();
    return typeof body?.version === "string" ? body.version : null;
  };
  const { ok, lines } = await checkEndpoints({
    endpoints,
    tag,
    ownedPrefixes,
    fetchVersion,
    attempts: Number(process.env.ATTEMPTS ?? 6),
    delayMs: Number(process.env.DELAY_SECONDS ?? 20) * 1000,
  });
  for (const line of lines) {
    console.log(line.startsWith("FAIL") ? `::error::${line}` : line);
  }
  process.exit(ok ? 0 : 1);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  await main(process.argv.slice(2));
}
