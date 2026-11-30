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
