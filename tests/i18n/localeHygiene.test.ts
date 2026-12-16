import { spawnSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";

// CCS-086: locale hygiene beyond key parity.
//   1. No new CJK `defaultValue` / positional default in t(...) calls: it
//      would show Chinese to en/ja users whenever the key is missing.
//   2. Orphan report: en.json keys nothing in src/ references.
// Both land with an allowlist that may only shrink. To refresh the lists
// after burning entries down, run:
//   I18N_ALLOWLIST_WRITE=1 pnpm vitest run tests/i18n/localeHygiene.test.ts

const repoRoot = path.resolve(__dirname, "../..");
const srcDir = path.join(repoRoot, "src");
const localesDir = path.join(srcDir, "i18n/locales");
const CJK_ALLOWLIST = path.join(__dirname, "cjkDefaults.allowlist.json");
const ORPHAN_ALLOWLIST = path.join(__dirname, "orphanKeys.allowlist.json");
const WRITE = process.env.I18N_ALLOWLIST_WRITE === "1";

const CJK = /[぀-ヿ㐀-鿿豈-﫿]/;
const PLURAL_SUFFIX = /_(zero|one|two|few|many|other)$/;

type LocaleTree = { [key: string]: string | LocaleTree };

const listSourceFiles = (dir: string): string[] =>
  readdirSync(dir).flatMap((name) => {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) {
      return full === localesDir ? [] : listSourceFiles(full);
    }
    return /\.(ts|tsx)$/.test(name) && !/\.test\.tsx?$/.test(name)
      ? [full]
      : [];
  });

const sources = listSourceFiles(srcDir).map((file) => ({
  file: path.relative(repoRoot, file).split(path.sep).join("/"),
  text: readFileSync(file, "utf8"),
}));

// Keys the backend sends as `AppError` codes (CCS-089) are referenced from
// Rust: `AppError::localized("key", …)` / `localized_with("key", …)`.
const listRustFiles = (dir: string): string[] =>
  readdirSync(dir).flatMap((name) => {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) return listRustFiles(full);
    return name.endsWith(".rs") ? [full] : [];
  });
const backendKeyLiterals = new Set(
  listRustFiles(path.join(repoRoot, "src-tauri/src")).flatMap((file) =>
    [
      ...readFileSync(file, "utf8").matchAll(
        /\blocalized(?:_with)?\(\s*"([A-Za-z][\w-]*(?:\.[\w-]+)+)"/g,
      ),
    ].map((m) => m[1]),
  ),
);

const readJson = <T>(file: string, fallback: T): T =>
  existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as T) : fallback;

/** Count CJK defaults per file: `defaultValue: "…"` and `t("key", "…")`. */
const countCjkDefaults = (text: string): number => {
  const quoted = String.raw`(["'\x60])((?:\\.|(?!\1).)*)\1`;
  const patterns = [
    new RegExp(String.raw`defaultValue\s*:\s*` + quoted, "g"),
    new RegExp(
      String.raw`\bt\(\s*["'\x60][\w.-]+["'\x60]\s*,\s*` + quoted,
      "g",
    ),
  ];
  let count = 0;
  for (const pattern of patterns) {
    for (const match of text.matchAll(pattern)) {
      if (CJK.test(match[2])) count += 1;
    }
  }
  return count;
};

const flattenLeaves = (
  tree: LocaleTree,
  prefix = "",
  leaves: string[] = [],
  groups: Set<string> = new Set(),
): { leaves: string[]; groups: Set<string> } => {
  for (const [key, value] of Object.entries(tree)) {
    const full = prefix ? `${prefix}.${key}` : key;
    if (value !== null && typeof value === "object") {
      groups.add(full);
      flattenLeaves(value, full, leaves, groups);
    } else {
      leaves.push(full);
    }
  }
  return { leaves, groups };
};

/**
 * en.json keys that no source file references. A key counts as referenced
 * when its (plural-folded) path appears as a string literal, when it starts
 * with a literal prefix used to build keys (`\`a.b.${x}\``, `"a.b." + x`), or
 * when a literal names one of its parent groups (e.g. the
 * `buildSyncMessages("settings.s3Sync", …)` prefix helpers).
 */
const findOrphans = (): string[] => {
  const en = JSON.parse(
    readFileSync(path.join(localesDir, "en.json"), "utf8"),
  ) as LocaleTree;
  const { leaves, groups } = flattenLeaves(en);
  const literals = new Set<string>(backendKeyLiterals);
  const prefixes = new Set<string>();
  for (const { text } of sources) {
    for (const m of text.matchAll(/["'`]([A-Za-z][\w-]*(?:\.[\w-]+)+)["'`]/g)) {
      literals.add(m[1]);
      if (groups.has(m[1])) prefixes.add(`${m[1]}.`);
    }
    for (const m of text.matchAll(/`([A-Za-z][\w-]*(?:\.[\w-]+)*\.)\$\{/g)) {
      prefixes.add(m[1]);
    }
    for (const m of text.matchAll(
      /["']([A-Za-z][\w-]*(?:\.[\w-]+)*\.)["']\s*\+/g,
    )) {
      prefixes.add(m[1]);
    }
  }
  const prefixList = [...prefixes];
  return leaves
    .filter((key) => {
      const base = key.replace(PLURAL_SUFFIX, "");
      return !literals.has(base) && !prefixList.some((p) => base.startsWith(p));
    })
    .sort();
};

describe("CJK default values (CCS-086)", () => {
  it("counts defaultValue and positional defaults", () => {
    expect(countCjkDefaults('t("a.b", { defaultValue: "中文" })')).toBe(1);
    expect(countCjkDefaults("t('a.b', '日本語')")).toBe(1);
    expect(countCjkDefaults('t("a.b", { defaultValue: "English" })')).toBe(0);
    expect(countCjkDefaults('t("a.b")')).toBe(0);
  });

  it("no file gains a CJK default beyond the allowlist", () => {
    const actual: Record<string, number> = {};
    for (const { file, text } of sources) {
      const count = countCjkDefaults(text);
      if (count > 0) actual[file] = count;
    }
    if (WRITE) {
      const sorted = Object.fromEntries(
        Object.entries(actual).sort(([a], [b]) => a.localeCompare(b)),
      );
      writeFileSync(CJK_ALLOWLIST, `${JSON.stringify(sorted, null, 2)}\n`);
    }
    const allowed = readJson<Record<string, number>>(CJK_ALLOWLIST, {});
    const grown = Object.entries(actual)
      .filter(([file, count]) => count > (allowed[file] ?? 0))
      .map(
        ([file, count]) =>
          `${file}: ${count} CJK defaults (allowlist ${allowed[file] ?? 0}). Use an en.json key without a Chinese defaultValue.`,
      );
    expect(grown).toEqual([]);
    // Burn-down: lower the allowlist when a file improves.
    const stale = Object.entries(allowed)
      .filter(([file, count]) => (actual[file] ?? 0) < count)
      .map(
        ([file, count]) =>
          `${file}: allowlist ${count}, now ${actual[file] ?? 0}. Lower ${path.basename(CJK_ALLOWLIST)}.`,
      );
    expect(stale).toEqual([]);
  });
});

describe("orphan locale keys (CCS-086)", () => {
  it("the orphan report is empty apart from the allowlist", () => {
    const orphans = findOrphans();
    if (WRITE) {
      writeFileSync(ORPHAN_ALLOWLIST, `${JSON.stringify(orphans, null, 2)}\n`);
    }
    const allowed = new Set(readJson<string[]>(ORPHAN_ALLOWLIST, []));
    const actual = new Set(orphans);
    expect({
      newOrphans: orphans.filter((key) => !allowed.has(key)),
      noLongerOrphans: [...allowed].filter((key) => !actual.has(key)),
    }).toEqual({ newOrphans: [], noLongerOrphans: [] });
  });

  it("flags a key nothing references", () => {
    // Guard against the detector silently matching everything.
    expect(findOrphans().length).toBeGreaterThan(0);
  });
});

describe("check-i18n script (CCS-086)", () => {
  it("fails when a key is added only to zh.json", () => {
    const dir = mkdtempSync(path.join(tmpdir(), "ccs-i18n-"));
    try {
      cpSync(localesDir, dir, { recursive: true });
      const zhFile = path.join(dir, "zh.json");
      const zh = JSON.parse(readFileSync(zhFile, "utf8")) as LocaleTree;
      zh.onlyInZh = "仅中文";
      writeFileSync(zhFile, JSON.stringify(zh));
      const run = (localeDir: string) =>
        spawnSync(
          process.execPath,
          [path.join(repoRoot, "scripts/check-i18n.mjs"), localeDir],
          { encoding: "utf8" },
        );
      const failed = run(dir);
      expect(failed.status).toBe(1);
      expect(failed.stderr).toContain("onlyInZh");
      expect(run(localesDir).status).toBe(0);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
