#!/usr/bin/env node
// CCS-810: every guide exists in English, Chinese and Japanese.
//
// - docs/guides/<name>-<lang>.md: each <name> needs -en, -zh and -ja.
// - docs/user-manual/<lang>/: en, zh and ja hold the same set of files.
// - No stray design docs / PRDs at the repo root (they live in docs/design/).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const LANGS = ["en", "zh", "ja"];
const ROOT_DOCS = new Set([
  "README.md",
  "README_ZH.md",
  "README_JA.md",
  "README_DE.md",
  "CHANGELOG.md",
  "CONTRIBUTING.md",
  "CODE_OF_CONDUCT.md",
  "SECURITY.md",
  "SUPPORT.md",
  "RELEASING.md",
  "ARCHITECTURE.md",
  "CLAUDE.md",
  "AGENTS.md",
  "GEMINI.md",
  "CODEBUDDY.md",
]);

export function missingGuideTranslations(files) {
  const byName = new Map();
  for (const file of files) {
    const m = /^(.+)-(en|zh|ja)\.md$/.exec(file);
    if (!m) {
      byName.set(file, new Set());
      continue;
    }
    if (!byName.has(m[1])) byName.set(m[1], new Set());
    byName.get(m[1]).add(m[2]);
  }
  const problems = [];
  for (const [name, langs] of [...byName].sort()) {
    const missing = LANGS.filter((l) => !langs.has(l));
    if (missing.length) {
      problems.push(
        langs.size
          ? `docs/guides/${name}: missing ${missing.map((l) => `${name}-${l}.md`).join(", ")}`
          : `docs/guides/${name}: name guides <name>-{${LANGS.join(",")}}.md`,
      );
    }
  }
  return problems;
}

const CONTRIBUTING_SPLIT = "\n---\n\n# 贡献指南";

/** `a/{b,c}.json` -> [`a/b.json`, `a/c.json`] (one level). */
function expandBraces(text) {
  const m = /\{([^{}]+)\}/.exec(text);
  if (!m) return [text];
  return m[1]
    .split(",")
    .map(
      (part) =>
        text.slice(0, m.index) + part + text.slice(m.index + m[0].length),
    );
}

/** Repository paths written in backticks or relative links. */
export function mentionedPaths(markdown) {
  const out = new Set();
  for (const m of markdown.matchAll(/`([^`\s]+)`/g)) {
    const token = m[1].replace(/[.,:;]+$/, "");
    if (/^[a-z]+:\/\//i.test(token) || token.startsWith("--")) continue;
    // Path-like: a directory separator or a file name with an extension we
    // keep in the repository; package.json#field counts as package.json.
    const file = token.split("#")[0];
    if (
      file.includes("/") ||
      /^[\w.-]+\.(md|json|toml|ya?ml|mjs|ts|tsx|rs|sh)$/.test(file) ||
      /^\.[\w-]+$/.test(file)
    ) {
      if (/[*]/.test(file) || /^[A-Z_]+=/.test(file)) continue;
      for (const expanded of expandBraces(file)) out.add(expanded);
    }
  }
  for (const m of markdown.matchAll(/\]\(\.\/([^)#\s]+)/g)) out.add(m[1]);
  return [...out];
}

/** Mentioned paths of CONTRIBUTING that do not exist (CCS-1423). */
export function missingContributingPaths(markdown, exists) {
  return mentionedPaths(markdown).filter((p) => {
    // `<feature>/<lng>.json`: the directory before the placeholder must exist.
    const concrete = p.includes("<") ? p.slice(0, p.indexOf("<")) : p;
    return !exists(concrete.replace(/\/$/, "") || ".");
  });
}

/**
 * The English and Chinese halves of CONTRIBUTING describe the same things:
 * same headings structure, commands, paths, code blocks and checklist.
 */
export function contributingSectionDiffs(markdown) {
  const at = markdown.indexOf(CONTRIBUTING_SPLIT);
  if (at < 0) return ["CONTRIBUTING.md: no Chinese section (# 贡献指南)"];
  const halves = [markdown.slice(0, at), markdown.slice(at)];
  const shape = (text) => ({
    headings: (text.match(/^#{2,3} /gm) ?? []).length,
    tableRows: (text.match(/^\| `/gm) ?? []).length,
    checklist: (text.match(/^- \[ \]/gm) ?? []).length,
    // Comment lines inside code blocks are translated.
    codeBlocks: (text.match(/^```[\s\S]*?^```/gm) ?? [])
      .join("\n")
      .split("\n")
      .filter((line) => !line.startsWith("#"))
      .join("\n"),
    code: [...new Set([...text.matchAll(/`([^`\n]+)`/g)].map((m) => m[1]))]
      .sort()
      .join("\n"),
  });
  const [en, zh] = halves.map(shape);
  const diffs = [];
  for (const key of Object.keys(en)) {
    if (en[key] !== zh[key]) {
      if (key === "code") {
        const a = new Set(en.code.split("\n"));
        const b = new Set(zh.code.split("\n"));
        const onlyEn = [...a].filter((x) => !b.has(x));
        const onlyZh = [...b].filter((x) => !a.has(x));
        diffs.push(
          `CONTRIBUTING.md: inline code differs between English and Chinese (only English: ${onlyEn.join(", ") || "-"}; only Chinese: ${onlyZh.join(", ") || "-"})`,
        );
      } else {
        diffs.push(
          `CONTRIBUTING.md: ${key} differ between English and Chinese`,
        );
      }
    }
  }
  return diffs;
}

/**
 * CCS-1426: CHANGELOG starts with an `## [Unreleased]` section, and every
 * language's installation page shows the download verification commands
 * and the release channels.
 */
export function releaseDocProblems({ changelog, installation }) {
  const problems = [];
  const first = /^## \[([^\]]+)\]/m.exec(changelog)?.[1];
  if (first !== "Unreleased") {
    problems.push(
      `CHANGELOG.md: the first section must be "## [Unreleased]" (found "${first ?? "none"}")`,
    );
  }
  for (const [lang, text] of Object.entries(installation)) {
    for (const needle of [
      "SHA256SUMS",
      "gh attestation verify",
      "SmartScreen",
      "beta",
    ]) {
      if (!text.includes(needle)) {
        problems.push(
          `docs/user-manual/${lang}/1-getting-started/1.2-installation.md: missing "${needle}" (download verification / release channels)`,
        );
      }
    }
  }
  return problems;
}

/** CCS-1425: phase-2 features the user manual must document. */
export const MANUAL_FEATURES = [
  "CCS-701",
  "CCS-702",
  "CCS-703",
  "CCS-704",
  "CCS-705",
  "CCS-706",
  "CCS-707",
  "CCS-708",
  "CCS-711",
  "CCS-714",
  "CCS-717",
  "CCS-718",
  "CCS-722",
  "CCS-723",
  "CCS-725",
  "CCS-729",
  "CCS-735",
  "CCS-801",
];

/**
 * Every required feature maps (docs/user-manual/feature-map.json) to a
 * page that exists in each language and is linked from its README.
 * `pages[lang]` is the set of manual files, `readmes[lang]` the README.
 */
export function featureMapProblems({ map, pages, readmes }) {
  const problems = [];
  const features = map?.features ?? {};
  for (const ticket of MANUAL_FEATURES) {
    if (!features[ticket]) {
      problems.push(`docs/user-manual/feature-map.json: ${ticket} has no page`);
    }
  }
  for (const [ticket, page] of Object.entries(features)) {
    for (const lang of LANGS) {
      if (!pages[lang]?.has(page)) {
        problems.push(
          `docs/user-manual/${lang}/${page} (${ticket}) does not exist`,
        );
      } else if (!readmes[lang]?.includes(`](./${page})`)) {
        problems.push(
          `docs/user-manual/${lang}/README.md does not link ${page} (${ticket})`,
        );
      }
    }
  }
  return problems;
}

function listFiles(dir, base = dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) listFiles(full, base, out);
    else out.push(path.relative(base, full).split(path.sep).join("/"));
  }
  return out;
}

function main() {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const problems = [];

  const guides = path.join(root, "docs", "guides");
  problems.push(
    ...missingGuideTranslations(
      fs.readdirSync(guides).filter((f) => f.endsWith(".md")),
    ),
  );

  const manual = path.join(root, "docs", "user-manual");
  const sets = Object.fromEntries(
    LANGS.map((l) => [l, new Set(listFiles(path.join(manual, l)))]),
  );
  for (const lang of LANGS.slice(1)) {
    for (const f of sets.en) {
      if (!sets[lang].has(f))
        problems.push(`docs/user-manual/${lang}/${f} is missing`);
    }
    for (const f of sets[lang]) {
      if (!sets.en.has(f)) problems.push(`docs/user-manual/en/${f} is missing`);
    }
  }

  problems.push(
    ...featureMapProblems({
      map: JSON.parse(
        fs.readFileSync(path.join(manual, "feature-map.json"), "utf8"),
      ),
      pages: sets,
      readmes: Object.fromEntries(
        LANGS.map((l) => [
          l,
          fs.readFileSync(path.join(manual, l, "README.md"), "utf8"),
        ]),
      ),
    }),
  );

  const contributing = fs.readFileSync(
    path.join(root, "CONTRIBUTING.md"),
    "utf8",
  );
  for (const p of missingContributingPaths(contributing, (rel) =>
    fs.existsSync(path.join(root, rel)),
  )) {
    problems.push(`CONTRIBUTING.md mentions ${p}, which does not exist`);
  }
  problems.push(...contributingSectionDiffs(contributing));

  problems.push(
    ...releaseDocProblems({
      changelog: fs.readFileSync(path.join(root, "CHANGELOG.md"), "utf8"),
      installation: Object.fromEntries(
        LANGS.map((l) => [
          l,
          fs.readFileSync(
            path.join(manual, l, "1-getting-started/1.2-installation.md"),
            "utf8",
          ),
        ]),
      ),
    }),
  );

  for (const f of fs.readdirSync(root)) {
    if (f.endsWith(".md") && !ROOT_DOCS.has(f)) {
      problems.push(
        `${f}: design docs belong in docs/design/, not the repo root`,
      );
    }
  }

  if (problems.length) {
    console.error(
      `Docs check failed:\n${problems.map((p) => `  - ${p}`).join("\n")}`,
    );
    process.exit(1);
  }
  console.log(
    `Docs OK: guides and user manual in ${LANGS.join("/")} (${sets.en.size} manual pages).`,
  );
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
