#!/usr/bin/env node
// Release notes from conventional commits (CCS-811).
//
//   node scripts/release-notes.mjs --tag v4.1.0 [--from v4.0.2] \
//     [--repo owner/name] --out release-body.md
//       Release body: trilingual download / verification header, the
//       changes since the previous tag grouped by type, and links to the
//       hand-written docs/release-notes/<tag>-{en,zh,ja}.md when they exist.
//       Used by the release workflow on every tag.
//
//   node scripts/release-notes.mjs --tag v4.1.0 --scaffold
//       Creates docs/release-notes/<tag>-{en,zh,ja}.md drafts (localized
//       headings, the same generated change list) for whoever writes the
//       highlights. Existing files are never overwritten.
//
// The previous tag is the newest `v*` tag below --tag; for a stable tag
// pre-releases are skipped, so the notes cover the whole beta cycle.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { compareVersions, parseVersion } from "./updater-manifest.mjs";

const SECTIONS = [
  ["breaking", { en: "Breaking changes", zh: "破坏性变更", ja: "破壊的変更" }],
  ["feat", { en: "Features", zh: "新功能", ja: "新機能" }],
  ["fix", { en: "Bug fixes", zh: "问题修复", ja: "バグ修正" }],
  ["perf", { en: "Performance", zh: "性能", ja: "パフォーマンス" }],
  ["refactor", { en: "Refactoring", zh: "重构", ja: "リファクタリング" }],
  ["docs", { en: "Documentation", zh: "文档", ja: "ドキュメント" }],
  ["test", { en: "Tests", zh: "测试", ja: "テスト" }],
  [
    "ci",
    {
      en: "CI, build and release",
      zh: "CI、构建与发布",
      ja: "CI・ビルド・リリース",
    },
  ],
  ["other", { en: "Other changes", zh: "其他变更", ja: "その他の変更" }],
];
const TYPE_TO_SECTION = {
  feat: "feat",
  fix: "fix",
  perf: "perf",
  refactor: "refactor",
  docs: "docs",
  test: "test",
  ci: "ci",
  build: "ci",
};
// Never listed: housekeeping and merge noise.
const SKIP_TYPES = new Set(["chore", "style", "revert"]);

const CONVENTIONAL = /^(\w+)(?:\(([^)]+)\))?(!)?:\s+(.+)$/;

/** @returns {{type: string, scope: string|null, breaking: boolean, subject: string} | null} */
export function parseCommit(subject, body = "") {
  if (/^Merge (branch|pull request|remote-tracking)/.test(subject)) return null;
  const m = CONVENTIONAL.exec(subject.trim());
  const breaking = /^BREAKING[ -]CHANGE:/m.test(body);
  if (!m) {
    return { type: "other", scope: null, breaking, subject: subject.trim() };
  }
  return {
    type: m[1].toLowerCase(),
    scope: m[2] ?? null,
    breaking: breaking || m[3] === "!",
    subject: m[4].trim(),
  };
}

/** Groups parsed commits into the ordered SECTIONS. */
export function groupCommits(commits) {
  const groups = new Map(SECTIONS.map(([key]) => [key, []]));
  for (const c of commits) {
    if (!c || SKIP_TYPES.has(c.type)) continue;
    const key = c.breaking ? "breaking" : (TYPE_TO_SECTION[c.type] ?? "other");
    groups.get(key).push(c);
  }
  return groups;
}

function linkRefs(text, repo) {
  if (!repo) return text;
  return text.replace(
    /(^|[\s(])#(\d+)\b/g,
    (_, pre, n) => `${pre}[#${n}](https://github.com/${repo}/pull/${n})`,
  );
}

export function renderChanges(groups, { lang = "en", repo } = {}) {
  const out = [];
  for (const [key, titles] of SECTIONS) {
    const items = groups.get(key) ?? [];
    if (!items.length) continue;
    out.push(`### ${titles[lang]}`, "");
    for (const c of items) {
      const scope = c.scope ? `**${c.scope}:** ` : "";
      out.push(`- ${scope}${linkRefs(c.subject, repo)}`);
    }
    out.push("");
  }
  return out.length ? out.join("\n") : "_No user-facing changes._\n";
}

/** Newest tag below `tag`; stable tags skip pre-releases. */
export function previousTag(tags, tag) {
  const stable = parseVersion(tag)?.pre.length === 0;
  return (
    tags
      .filter((t) => parseVersion(t))
      .filter((t) => compareVersions(t, tag) < 0)
      .filter((t) => !stable || parseVersion(t).pre.length === 0)
      .sort((a, b) => compareVersions(b, a))[0] ?? null
  );
}

export function releaseHeader(tag, repo) {
  const d = (suffix) => `\`CC-Switch-${tag}-${suffix}\``;
  return [
    `## CC Switch ${tag}`,
    "",
    "🌐 **Only Official Website / 唯一官方网站 / 唯一の公式サイト**: [ccswitch.io](https://ccswitch.io)",
    "",
    "### Downloads / 下载 / ダウンロード",
    "",
    "| Platform / 平台 / プラットフォーム | Installer / 安装版 / インストーラー | Portable / 绿色版 / ポータブル |",
    "| --- | --- | --- |",
    `| macOS (Universal) | ${d("macOS.dmg")} | ${d("macOS.zip")} |`,
    `| Windows x86_64 | ${d("Windows.msi")} | ${d("Windows-Portable.zip")} |`,
    `| Windows ARM64 | ${d("Windows-arm64.msi")} | ${d("Windows-arm64-Portable.zip")} |`,
    `| Linux x86_64 | ${d("Linux-x86_64.AppImage")} / \`.deb\` / \`.rpm\` | |`,
    `| Linux ARM64 | ${d("Linux-arm64.AppImage")} / \`.deb\` / \`.rpm\` | |`,
    "",
    "- **EN** — `.tar.gz` / `.sig` / `latest.json` are for the in-app updater; no need to download them. The macOS build is signed and notarized by Apple.",
    "- **中文** — `.tar.gz` / `.sig` / `latest.json` 为应用内自动更新专用，无需手动下载。macOS 版本已通过 Apple 代码签名和公证，可直接安装使用。",
    "- **日本語** — `.tar.gz` / `.sig` / `latest.json` はアプリ内アップデーター用で、手動でダウンロードする必要はありません。macOS 版は Apple の署名と公証済みです。",
    "",
    "**Verify / 校验 / 検証**: `sha256sum -c SHA256SUMS --ignore-missing` · " +
      `\`gh attestation verify <file> --repo ${repo}\` · SBOM: \`*.cdx.json\``,
    "",
  ].join("\n");
}

const NOTES_LINK_LABEL = { en: "English", zh: "中文", ja: "日本語" };

export function releaseBody({ tag, repo, groups, notesFiles = [] }) {
  const parts = [releaseHeader(tag, repo)];
  if (notesFiles.length) {
    const links = notesFiles.map(
      (f) =>
        `[${NOTES_LINK_LABEL[f.lang]}](https://github.com/${repo}/blob/${tag}/docs/release-notes/${f.name})`,
    );
    parts.push(
      `**Release notes / 发布说明 / リリースノート**: ${links.join(" | ")}`,
      "",
    );
  }
  parts.push(
    "## What's changed / 变更 / 変更点",
    "",
    renderChanges(groups, { repo }),
  );
  return parts.join("\n");
}

function git(args, cwd) {
  return execFileSync("git", args, { cwd, encoding: "utf8" });
}

function collectCommits(root, from, tag) {
  const range = from ? `${from}..${tag}` : tag;
  const raw = git(
    [
      "log",
      "--no-merges",
      "--format=%s%x1f%b%x1e",
      range,
      ...(from ? [] : ["-n", "200"]),
    ],
    root,
  );
  return raw
    .split("\x1e")
    .map((entry) => entry.trim())
    .filter(Boolean)
    .map((entry) => {
      const [subject, body = ""] = entry.split("\x1f");
      return parseCommit(subject, body);
    });
}

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i++) {
    const key = argv[i].replace(/^--/, "");
    if (key === "scaffold") args.scaffold = true;
    else args[key] = argv[++i];
  }
  if (!args.tag || !parseVersion(args.tag)) {
    throw new Error("--tag vX.Y.Z[-pre] is required");
  }
  return args;
}

function main() {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const args = parseArgs(process.argv.slice(2));
  const repo = args.repo ?? "farion1231/cc-switch";
  const tags = git(["tag", "--list", "v*"], root).split("\n").filter(Boolean);
  const from = args.from ?? previousTag(tags, args.tag);
  const groups = groupCommits(collectCommits(root, from, args.tag));
  console.error(`Changes ${from ?? "(start)"}..${args.tag}`);

  const notesDir = path.join(root, "docs", "release-notes");
  if (args.scaffold) {
    for (const lang of ["en", "zh", "ja"]) {
      const file = path.join(notesDir, `${args.tag}-${lang}.md`);
      if (fs.existsSync(file)) {
        console.error(`exists, kept: ${path.relative(root, file)}`);
        continue;
      }
      const others = ["en", "zh", "ja"]
        .filter((l) => l !== lang)
        .map((l) => `[${NOTES_LINK_LABEL[l]} →](${args.tag}-${l}.md)`)
        .join(" | ");
      const text = [
        `# CC Switch ${args.tag}`,
        "",
        "> TODO: highlights",
        "",
        `**${others}**`,
        "",
        "---",
        "",
        renderChanges(groups, { lang, repo }),
      ].join("\n");
      fs.writeFileSync(file, text);
      console.error(`wrote ${path.relative(root, file)}`);
    }
    return;
  }

  const notesFiles = ["en", "zh", "ja"]
    .map((lang) => ({ lang, name: `${args.tag}-${lang}.md` }))
    .filter((f) => fs.existsSync(path.join(notesDir, f.name)));
  const body = releaseBody({ tag: args.tag, repo, groups, notesFiles });
  if (args.out) fs.writeFileSync(args.out, body);
  else process.stdout.write(body);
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
