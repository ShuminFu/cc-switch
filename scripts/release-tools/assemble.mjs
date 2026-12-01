#!/usr/bin/env node
// REL-03 / REL-05: turn the built release assets into a publishable set.
//
//   node scripts/release-tools/assemble.mjs --dir release-assets --tag v3.18.0 \
//     --repo farion1231/cc-switch --notes docs/release-notes/v3.18.0-en.md \
//     --body release-body.md
//
// Writes into --dir:
//   latest.json   updater manifest: one entry per platform that has a .sig,
//                 `notes` = the release notes' summary (not "Release vX")
//   SHA256SUMS    sha256 of every asset (including latest.json and SBOMs),
//                 `sha256sum -c` format; attested by the workflow
// and the GitHub release body (notes + downloads + verification) to --body.
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

/** Which updater platform keys an asset file serves. */
export function platformsFor(fileName) {
  if (fileName.endsWith("-debug.tar.gz")) return []; // REL-04 symbols
  if (fileName.endsWith(".tar.gz")) return ["darwin-aarch64", "darwin-x86_64"]; // universal
  if (/-Windows-arm64\.msi$/.test(fileName)) return ["windows-aarch64"];
  if (/-Windows\.msi$/.test(fileName)) return ["windows-x86_64"];
  if (/-Linux-arm64\.AppImage$/i.test(fileName)) return ["linux-aarch64"];
  if (/-Linux-x86_64\.AppImage$/i.test(fileName)) return ["linux-x86_64"];
  return [];
}

/** The summary of a release-notes file: its first blockquote paragraph. */
export function notesSummary(markdown) {
  const lines = markdown.split("\n");
  const start = lines.findIndex(
    (l) => l.startsWith("> ") && !l.startsWith("> ["),
  );
  if (start < 0) {
    const para = lines.find((l) => l.trim() && !l.startsWith("#"));
    return (para ?? "").trim();
  }
  const out = [];
  for (let i = start; i < lines.length && lines[i].startsWith(">"); i++) {
    out.push(lines[i].replace(/^>\s?/, ""));
  }
  return out
    .join(" ")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

export function buildLatestJson({
  dir,
  tag,
  repo,
  notes,
  pubDate = new Date(),
}) {
  const base = `https://github.com/${repo}/releases/download/${tag}`;
  const platforms = {};
  for (const sig of fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".sig"))
    .sort()) {
    const asset = sig.slice(0, -".sig".length);
    const signature = fs.readFileSync(path.join(dir, sig), "utf8").trim();
    for (const key of platformsFor(asset)) {
      platforms[key] = { signature, url: `${base}/${asset}` };
    }
  }
  return {
    version: tag.replace(/^v/, ""),
    notes,
    pub_date: pubDate.toISOString().replace(/\.\d{3}Z$/, "Z"),
    platforms,
  };
}

export function sha256sums(dir) {
  return fs
    .readdirSync(dir)
    .filter(
      (f) => f !== "SHA256SUMS" && fs.statSync(path.join(dir, f)).isFile(),
    )
    .sort()
    .map((f) => {
      const hash = crypto
        .createHash("sha256")
        .update(fs.readFileSync(path.join(dir, f)))
        .digest("hex");
      return `${hash}  ${f}\n`;
    })
    .join("");
}

/** Release body: the notes with repo-relative links made absolute, then downloads and verification. */
export function releaseBody({ notesMarkdown, tag, repo }) {
  const blob = `https://github.com/${repo}/blob/${tag}/docs/release-notes/`;
  const notes = notesMarkdown.replace(
    /\]\((?!https?:|#|mailto:)([^)]+)\)/g,
    (_, link) => `](${new URL(link, `${blob}`).href})`,
  );
  return `${notes.trim()}

---

## Downloads

- **macOS**: \`CC-Switch-${tag}-macOS.dmg\` (recommended) or \`CC-Switch-${tag}-macOS.zip\`
- **Windows (x86_64)**: \`CC-Switch-${tag}-Windows.msi\` (installer) or \`CC-Switch-${tag}-Windows-Portable.zip\`
- **Windows (ARM64)**: \`CC-Switch-${tag}-Windows-arm64.msi\` or \`CC-Switch-${tag}-Windows-arm64-Portable.zip\`
- **Linux (x86_64 / ARM64)**: \`CC-Switch-${tag}-Linux-<arch>.AppImage\` / \`.deb\` / \`.rpm\`

\`.tar.gz\` / \`.sig\` / \`latest.json\` are for the in-app updater. \`*-dSYM.zip\` / \`*-pdb.zip\` / \`*-Linux-<arch>-debug.tar.gz\` are debug symbols for crash reports.

## Verify your download

\`\`\`sh
sha256sum -c SHA256SUMS --ignore-missing          # checksums
gh attestation verify <file> --repo ${repo}       # built by this repository's release workflow
\`\`\`

The SBOMs (\`cc-switch-${tag}-cargo.cdx.json\`, \`cc-switch-${tag}-npm.cdx.json\`) list every Rust and npm dependency. See SECURITY.md → "Verifying a release".
`;
}

function arg(name) {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : undefined;
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)
) {
  const dir = arg("--dir");
  const tag = arg("--tag");
  const repo = arg("--repo");
  const notesPath = arg("--notes");
  const bodyPath = arg("--body");
  if (!dir || !tag || !repo || !notesPath) {
    console.error(
      "usage: assemble.mjs --dir <assets> --tag <vX.Y.Z> --repo <owner/name> --notes <notes.md> [--body <out.md>]",
    );
    process.exit(2);
  }
  const notesMarkdown = fs.readFileSync(notesPath, "utf8");
  const latest = buildLatestJson({
    dir,
    tag,
    repo,
    notes: notesSummary(notesMarkdown),
  });
  if (!Object.keys(latest.platforms).length) {
    console.error(
      "::error::no updater signatures found; latest.json would be empty",
    );
    process.exit(1);
  }
  fs.writeFileSync(
    path.join(dir, "latest.json"),
    `${JSON.stringify(latest, null, 2)}\n`,
  );
  fs.writeFileSync(path.join(dir, "SHA256SUMS"), sha256sums(dir));
  if (bodyPath)
    fs.writeFileSync(bodyPath, releaseBody({ notesMarkdown, tag, repo }));
  console.log(`latest.json: ${Object.keys(latest.platforms).join(", ")}`);
  console.log(fs.readFileSync(path.join(dir, "SHA256SUMS"), "utf8"));
}
