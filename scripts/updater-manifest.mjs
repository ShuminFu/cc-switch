#!/usr/bin/env node
// Updater manifests per channel (CCS-801).
//
// The release workflow downloads every asset of the tag's release, then runs
//
//   node scripts/updater-manifest.mjs --assets dl --repo owner/name --tag vX.Y.Z \
//     --current-latest cur/latest.json --current-beta cur/beta.json --out out
//
// and gets in `out/`:
//
// - `release.json`  the manifest for this tag (uploaded to the tag's own
//                   release as `latest.json`, the pre-channel endpoint);
// - `latest.json`   only when this tag is stable and newer than the stable
//                   manifest currently published;
// - `beta.json`     when this tag (stable or pre-release) is newer than the
//                   beta manifest currently published.
//
// Both channel files go to the fixed `updater` release, which the app reads
// (`src-tauri/src/update_channel.rs`). Never moving a channel backwards keeps
// a hotfix on an older line from hiding a newer release.
//
// `--expect darwin-aarch64,...` (CCS-924) fails the run when any listed
// platform has no signed artifact, so a channel never moves with a platform
// missing.
//
// Two more subcommands used by the release workflow:
//
//   node scripts/updater-manifest.mjs fetch-current --repo owner/name \
//     --manifest-tag updater --dir current
//
// downloads the published channel manifests and fails closed (CCS-925): a
// manifest listed on the `updater` release must download and parse; only a
// manifest that is not listed counts as "not published yet".
//
//   node scripts/updater-manifest.mjs make-latest --repo owner/name --tag vX.Y.Z
//
// prints `make_latest=true|false` (also to $GITHUB_OUTPUT): only a stable tag
// newer than the current /releases/latest becomes "latest" (CCS-1040).
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Parse `1.2.3`, `v1.2.3-beta.1`; returns null for anything else. */
export function parseVersion(raw) {
  const m =
    /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(
      String(raw ?? "").trim(),
    );
  if (!m) return null;
  return {
    major: Number(m[1]),
    minor: Number(m[2]),
    patch: Number(m[3]),
    pre: m[4] ? m[4].split(".") : [],
  };
}

/** SemVer 2.0 precedence: negative when a < b, 0 when equal, positive when a > b. */
export function compareVersions(a, b) {
  const va = parseVersion(a);
  const vb = parseVersion(b);
  if (!va || !vb) throw new Error(`not a version: ${!va ? a : b}`);
  for (const k of ["major", "minor", "patch"]) {
    if (va[k] !== vb[k]) return va[k] - vb[k];
  }
  if (!va.pre.length || !vb.pre.length) {
    return (va.pre.length ? -1 : 0) + (vb.pre.length ? 1 : 0);
  }
  for (let i = 0; i < Math.max(va.pre.length, vb.pre.length); i++) {
    const x = va.pre[i];
    const y = vb.pre[i];
    if (x === undefined) return -1;
    if (y === undefined) return 1;
    const nx = /^\d+$/.test(x);
    const ny = /^\d+$/.test(y);
    if (nx && ny && Number(x) !== Number(y)) return Number(x) - Number(y);
    if (nx !== ny) return nx ? -1 : 1;
    if (x !== y) return x < y ? -1 : 1;
  }
  return 0;
}

export function isPrerelease(version) {
  const v = parseVersion(version);
  if (!v) throw new Error(`not a version: ${version}`);
  return v.pre.length > 0;
}

/** Every platform the updater serves; `--expect` in the release workflow. */
export const UPDATER_PLATFORMS = [
  "darwin-aarch64",
  "darwin-x86_64",
  "windows-x86_64",
  "windows-aarch64",
  "linux-x86_64",
  "linux-aarch64",
];

// Asset name -> updater platform keys. The macOS build is universal, so one
// archive serves both architectures.
const PLATFORM_RULES = [
  [/\.tar\.gz$/, ["darwin-aarch64", "darwin-x86_64"]],
  [/-Windows-arm64\.msi$/, ["windows-aarch64"]],
  [/-Windows\.msi$/, ["windows-x86_64"]],
  [/-Linux-arm64\.appimage$/i, ["linux-aarch64"]],
  [/-Linux-x86_64\.appimage$/i, ["linux-x86_64"]],
];

/**
 * @param {{ version: string, notes: string, pubDate: string, baseUrl: string,
 *           artifacts: { name: string, signature: string }[] }} input
 */
export function buildManifest({ version, notes, pubDate, baseUrl, artifacts }) {
  const platforms = {};
  for (const { name, signature } of artifacts) {
    const rule = PLATFORM_RULES.find(([re]) => re.test(name));
    if (!rule || !signature) continue;
    for (const key of rule[1]) {
      platforms[key] = { signature, url: `${baseUrl}/${name}` };
    }
  }
  return { version, notes, pub_date: pubDate, platforms };
}

/**
 * Which channel manifests to publish for `manifest`.
 * @returns {{ latest: object | null, beta: object | null }}
 */
export function channelUpdates(manifest, currentLatest, currentBeta) {
  // A missing manifest is a first publish; one without a valid version is
  // an error rather than "unpublished" (CCS-925: fail closed).
  const newer = (current) => {
    if (current == null) return true;
    if (!parseVersion(current.version)) {
      throw new Error(
        `published manifest has no valid version: ${JSON.stringify(current.version)}`,
      );
    }
    return compareVersions(manifest.version, current.version) > 0;
  };
  return {
    latest:
      !isPrerelease(manifest.version) && newer(currentLatest) ? manifest : null,
    beta: newer(currentBeta) ? manifest : null,
  };
}

/** Platforms of `expected` that `manifest` does not serve. */
export function missingPlatforms(manifest, expected) {
  return expected.filter((key) => !manifest.platforms?.[key]);
}

/**
 * Whether the release of `tag` should be marked "latest" on GitHub
 * (CCS-1040): pre-releases never; a stable tag only when no release is
 * "latest" yet or it is not older than the current one (re-running the same
 * tag keeps it latest). A hotfix on an older line stays off /releases/latest.
 */
export function shouldMakeLatest(tag, currentLatestTag) {
  if (isPrerelease(tag)) return false;
  if (!currentLatestTag || !parseVersion(currentLatestTag)) return true;
  return compareVersions(tag, currentLatestTag) >= 0;
}

/**
 * Runs the GitHub CLI. Returns `{ status, stdout, stderr }`; tests inject a
 * fake with the same shape.
 */
function runGh(args) {
  const r = spawnSync("gh", args, { encoding: "utf8" });
  if (r.error) throw r.error;
  return {
    status: r.status ?? 1,
    stdout: r.stdout ?? "",
    stderr: r.stderr ?? "",
  };
}

function ghOk(gh, args, what) {
  const r = gh(args);
  if (r.status !== 0) {
    throw new Error(
      `${what} failed (gh ${args[0]} ${args[1]}): ${r.stderr.trim()}`,
    );
  }
  return r.stdout;
}

/**
 * Downloads the channel manifests of the `manifestTag` release into `dir`
 * (CCS-925). Fails closed: the asset list must be readable, and a manifest
 * that is listed must download and parse as a manifest. Only a manifest that
 * is genuinely absent is reported as not published yet (first publish).
 *
 * @returns {Record<string, "fetched" | "absent">}
 */
export function fetchCurrentManifests({
  repo,
  manifestTag,
  dir,
  files = ["latest.json", "beta.json"],
  gh = runGh,
}) {
  const listed = JSON.parse(
    ghOk(
      gh,
      ["release", "view", manifestTag, "--repo", repo, "--json", "assets"],
      `listing the assets of release ${manifestTag}`,
    ),
  );
  if (!Array.isArray(listed?.assets)) {
    throw new Error(`release ${manifestTag}: no asset list in gh output`);
  }
  const names = new Set(listed.assets.map((a) => a.name));
  fs.mkdirSync(dir, { recursive: true });
  const result = {};
  for (const file of files) {
    const target = path.join(dir, file);
    fs.rmSync(target, { force: true });
    if (!names.has(file)) {
      result[file] = "absent";
      continue;
    }
    ghOk(
      gh,
      [
        "release",
        "download",
        manifestTag,
        "--repo",
        repo,
        "--pattern",
        file,
        "--dir",
        dir,
        "--clobber",
      ],
      `downloading ${file} from release ${manifestTag}`,
    );
    let parsed;
    try {
      parsed = JSON.parse(fs.readFileSync(target, "utf8"));
    } catch (error) {
      throw new Error(
        `${file} is published but could not be read: ${error.message}`,
      );
    }
    if (!parseVersion(parsed?.version)) {
      throw new Error(`${file} is published but has no valid version`);
    }
    result[file] = "fetched";
  }
  return result;
}

/** Tag of the release GitHub serves as /releases/latest, or null if none. */
export function currentLatestTag({ repo, gh = runGh }) {
  const r = gh(["api", `repos/${repo}/releases/latest`, "--jq", ".tag_name"]);
  if (r.status === 0) return r.stdout.trim() || null;
  // No release is "latest" yet: the API answers 404.
  if (/HTTP 404/.test(r.stderr)) return null;
  throw new Error(`reading /releases/latest failed: ${r.stderr.trim()}`);
}

function readManifest(file) {
  // fetch-current already failed closed on unreadable manifests; a file
  // that is missing here was never published.
  if (!file || !fs.existsSync(file)) return null;
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

function parseArgs(argv, required) {
  const args = {};
  for (let i = 0; i < argv.length; i += 2) {
    if (!argv[i].startsWith("--")) throw new Error(`unexpected ${argv[i]}`);
    args[argv[i].slice(2)] = argv[i + 1];
  }
  for (const req of required) {
    if (!args[req]) throw new Error(`--${req} is required`);
  }
  return args;
}

function setOutput(name, value) {
  console.log(`${name}=${value}`);
  if (process.env.GITHUB_OUTPUT) {
    fs.appendFileSync(process.env.GITHUB_OUTPUT, `${name}=${value}\n`);
  }
}

function mainFetchCurrent(argv) {
  const args = parseArgs(argv, ["repo", "manifest-tag", "dir"]);
  const result = fetchCurrentManifests({
    repo: args.repo,
    manifestTag: args["manifest-tag"],
    dir: args.dir,
  });
  for (const [file, state] of Object.entries(result)) {
    console.log(
      state === "fetched" ? `${file}: fetched` : `${file}: not published yet`,
    );
  }
}

function mainMakeLatest(argv) {
  const args = parseArgs(argv, ["repo", "tag"]);
  const latest = currentLatestTag({ repo: args.repo });
  const make = shouldMakeLatest(args.tag, latest);
  console.log(
    `current latest: ${latest ?? "(none)"}; ${args.tag} ${make ? "becomes" : "does not become"} latest`,
  );
  setOutput("make_latest", String(make));
}

function main() {
  const argv = process.argv.slice(2);
  if (argv[0] === "fetch-current") return mainFetchCurrent(argv.slice(1));
  if (argv[0] === "make-latest") return mainMakeLatest(argv.slice(1));
  const args = parseArgs(argv[0] === "build" ? argv.slice(1) : argv, [
    "assets",
    "repo",
    "tag",
    "out",
  ]);
  const version = args.tag.replace(/^v/, "");
  if (!parseVersion(version))
    throw new Error(`tag ${args.tag} is not a version`);

  const artifacts = fs
    .readdirSync(args.assets)
    .filter((f) => f.endsWith(".sig"))
    .map((sig) => ({
      name: sig.slice(0, -".sig".length),
      signature: fs.readFileSync(path.join(args.assets, sig), "utf8").trim(),
    }));
  const manifest = buildManifest({
    version,
    notes: `Release ${args.tag}`,
    pubDate: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
    baseUrl: `https://github.com/${args.repo}/releases/download/${args.tag}`,
    artifacts,
  });
  if (Object.keys(manifest.platforms).length === 0) {
    throw new Error(`no signed updater artifacts in ${args.assets}`);
  }
  if (args.expect) {
    const expected = args.expect
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const unknown = expected.filter((k) => !UPDATER_PLATFORMS.includes(k));
    if (unknown.length)
      throw new Error(`--expect: unknown platform ${unknown.join(", ")}`);
    const missing = missingPlatforms(manifest, expected);
    if (missing.length) {
      throw new Error(
        `missing signed updater artifacts for ${missing.join(", ")} in ${args.assets}`,
      );
    }
  }

  fs.mkdirSync(args.out, { recursive: true });
  const write = (name, data) => {
    fs.writeFileSync(
      path.join(args.out, name),
      JSON.stringify(data, null, 2) + "\n",
    );
    console.log(
      `wrote ${name} (${data.version}, ${Object.keys(data.platforms).join(", ")})`,
    );
  };
  write("release.json", manifest);
  const updates = channelUpdates(
    manifest,
    readManifest(args["current-latest"]),
    readManifest(args["current-beta"]),
  );
  if (updates.latest) write("latest.json", updates.latest);
  else console.log("stable channel unchanged");
  if (updates.beta) write("beta.json", updates.beta);
  else console.log("beta channel unchanged");
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
