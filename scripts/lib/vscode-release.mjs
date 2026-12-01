/**
 * CA-05: is integrations/vscode ready for the VS Code Marketplace and Open
 * VSX, and what will the release job do? The job (release.yml
 * `vscode-extension`) packages the .vsix, attaches it to the GitHub release
 * and publishes to each registry whose token is present, skipping a
 * registry that already has this version.
 */
import fs from "node:fs";
import path from "node:path";

const SEMVER = /^\d+\.\d+\.\d+$/;

/** Width/height of a PNG (IHDR), or null. */
export function pngSize(buf) {
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  if (buf.length < 24 || !buf.subarray(0, 8).equals(sig)) return null;
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
}

/** Lowest version a `^1.85.0` / `>=1.85.0` / `~1.85.0` range allows. */
export function minVersion(range) {
  const m = /(\d+)\.(\d+)\.(\d+)/.exec(String(range ?? ""));
  return m ? m.slice(1, 4).map(Number) : null;
}

const cmp = (a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];

/**
 * Problems that make vsce/ovsx refuse the package or the Marketplace page
 * look broken. `dir` is the extension folder.
 */
export function checkExtension(dir) {
  const problems = [];
  const pkg = JSON.parse(
    fs.readFileSync(path.join(dir, "package.json"), "utf8"),
  );
  const exists = (p) => fs.existsSync(path.join(dir, p));
  for (const field of [
    "name",
    "displayName",
    "description",
    "publisher",
    "license",
  ]) {
    if (!pkg[field]) problems.push(`package.json: "${field}" is missing`);
  }
  if (!SEMVER.test(pkg.version ?? "")) {
    problems.push(
      `package.json: version "${pkg.version}" is not x.y.z (Marketplace refuses pre-release tags)`,
    );
  }
  if (!/^https:\/\//.test(pkg.repository?.url ?? "")) {
    problems.push("package.json: repository.url must be an https URL");
  }
  const engine = minVersion(pkg.engines?.vscode);
  if (!engine) problems.push("package.json: engines.vscode is missing");
  const types = minVersion(pkg.devDependencies?.["@types/vscode"]);
  if (engine && types && cmp(types, engine) > 0) {
    problems.push(
      `@types/vscode ${types.join(".")} is newer than engines.vscode ${engine.join(".")} (vsce refuses this)`,
    );
  }
  if (!pkg.icon) {
    problems.push(
      'package.json: "icon" is missing (Marketplace listing needs one)',
    );
  } else if (!exists(pkg.icon)) {
    problems.push(`icon ${pkg.icon} does not exist`);
  } else {
    const size = pngSize(fs.readFileSync(path.join(dir, pkg.icon)));
    if (!size) problems.push(`icon ${pkg.icon} is not a PNG`);
    else if (size.width < 128 || size.height < 128) {
      problems.push(
        `icon is ${size.width}x${size.height}; at least 128x128 is required`,
      );
    }
  }
  for (const f of ["README.md", "LICENSE", ".vscodeignore"]) {
    if (!exists(f)) problems.push(`${f} is missing`);
  }
  if (!pkg.main || !/^\.\/out\//.test(pkg.main)) {
    problems.push(
      `main "${pkg.main}" should point into ./out (the compiled code)`,
    );
  }
  if (exists(".vscodeignore")) {
    const ignore = fs.readFileSync(path.join(dir, ".vscodeignore"), "utf8");
    for (const p of ["src/**", "node_modules/**"]) {
      if (!ignore.split(/\r?\n/).includes(p))
        problems.push(`.vscodeignore should list ${p}`);
    }
  }
  if (!/--baseContentUrl/.test(pkg.scripts?.package ?? "")) {
    problems.push(
      "scripts.package must pass --baseContentUrl (README has relative links)",
    );
  }
  return { problems, pkg };
}

/** Marketplace id and .vsix file name for a manifest. */
export function extensionId(pkg) {
  return `${pkg.publisher}.${pkg.name}`;
}
export function vsixName(pkg) {
  return `${pkg.name}-${pkg.version}.vsix`;
}

/**
 * What the release job will do. `published` maps registry → versions it
 * already has; `tokens` says which tokens are set.
 */
export function publishPlan(pkg, { tokens = {}, published = {} } = {}) {
  const registries = [
    {
      id: "marketplace",
      token: "VSCE_PAT",
      cmd: `npx --yes @vscode/vsce@3 publish --packagePath ${vsixName(pkg)}`,
    },
    {
      id: "open-vsx",
      token: "OVSX_PAT",
      cmd: `npx --yes ovsx@0 publish ${vsixName(pkg)}`,
    },
  ];
  return registries.map((r) => {
    if (!tokens[r.token]) {
      return { ...r, action: "skip", reason: `${r.token} is not set` };
    }
    if ((published[r.id] ?? []).includes(pkg.version)) {
      return {
        ...r,
        action: "skip",
        reason: `${pkg.version} is already published`,
      };
    }
    return {
      ...r,
      action: "publish",
      reason: `publish ${extensionId(pkg)}@${pkg.version}`,
    };
  });
}
