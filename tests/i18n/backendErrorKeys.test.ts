/**
 * CCS-089 AC2: every `AppError::localized` key the backend emits has a
 * translation in en, zh, zh-TW and ja, so `localizeAppError` renders it in
 * the selected UI language instead of the backend's zh/en fallback.
 *
 * `backendErrorKeys.allowlist.json` lists the keys that do not have locale
 * entries yet. Many of them carry runtime detail in their zh/en text, which a
 * static translation would drop, so they wait for `AppError::Localized` to
 * carry interpolation params. The list can only shrink: a key that gains its
 * translations, or that the backend stops emitting, must leave the list, and a
 * new key must be translated in all four locales.
 *
 * Refresh: I18N_ALLOWLIST_WRITE=1 pnpm vitest run tests/i18n/backendErrorKeys.test.ts
 */
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import ja from "@/i18n/locales/ja.json";

const ROOT = path.resolve(__dirname, "../..");
const ALLOWLIST = path.join(__dirname, "backendErrorKeys.allowlist.json");
const LOCALES: Record<string, unknown> = { en, zh, "zh-TW": zhTW, ja };

function rustFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...rustFiles(full));
    else if (entry.name.endsWith(".rs")) out.push(full);
  }
  return out;
}

// `#[cfg(test)]` (plus any further attributes) on an inline `mod NAME {` or a
// `mod NAME;` declaration.
const TEST_MOD_RE =
  /#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*([{;])/g;

/**
 * Index just past the `}` that closes the block whose `{` is at `open`.
 * Skips string, raw string, char literals and comments so braces inside them
 * do not count. Returns `source.length` when the block never closes.
 */
function matchingBraceEnd(source: string, open: number): number {
  let depth = 0;
  let i = open;
  const isIdent = (c: string | undefined) => !!c && /[A-Za-z0-9_]/.test(c);
  while (i < source.length) {
    const c = source[i];
    const next = source[i + 1];
    if (c === "/" && next === "/") {
      const eol = source.indexOf("\n", i);
      i = eol === -1 ? source.length : eol + 1;
      continue;
    }
    if (c === "/" && next === "*") {
      let nest = 1;
      i += 2;
      while (i < source.length && nest > 0) {
        if (source.startsWith("/*", i)) {
          nest += 1;
          i += 2;
        } else if (source.startsWith("*/", i)) {
          nest -= 1;
          i += 2;
        } else i += 1;
      }
      continue;
    }
    // Raw (byte) strings: r"…", r#"…"#, br##"…"##.
    if (
      c === "r" &&
      !isIdent(source[i - 1] === "b" ? source[i - 2] : source[i - 1])
    ) {
      const raw = /^r(#*)"/.exec(source.slice(i, i + 260));
      if (raw) {
        const close = `"${raw[1]}`;
        const end = source.indexOf(close, i + raw[0].length);
        i = end === -1 ? source.length : end + close.length;
        continue;
      }
    }
    if (c === '"') {
      i += 1;
      while (i < source.length && source[i] !== '"') {
        i += source[i] === "\\" ? 2 : 1;
      }
      i += 1;
      continue;
    }
    if (c === "'") {
      // Char literal ('x', '\n', '\u{7f}', '{') or a lifetime ('a).
      if (next === "\\") {
        const end = source.indexOf("'", i + 3);
        i = end === -1 ? source.length : end + 1;
        continue;
      }
      const cp = source.codePointAt(i + 1);
      const width = cp !== undefined && cp > 0xffff ? 2 : 1;
      if (source[i + 1 + width] === "'") {
        i += 2 + width;
        continue;
      }
      i += 1;
      continue;
    }
    if (c === "{") depth += 1;
    else if (c === "}") {
      depth -= 1;
      if (depth === 0) return i + 1;
    }
    i += 1;
  }
  return source.length;
}

/**
 * Production code only: drop the body of every inline `#[cfg(test)] mod NAME
 * { … }` block, wherever it sits in the file. `#[cfg(test)] mod NAME;`
 * declarations and all code after a test module stay in place.
 */
function withoutTestModules(source: string): string {
  let out = "";
  let from = 0;
  TEST_MOD_RE.lastIndex = 0;
  for (;;) {
    const match = TEST_MOD_RE.exec(source);
    if (!match) break;
    if (match[1] === ";") continue;
    const open = match.index + match[0].length - 1;
    const end = matchingBraceEnd(source, open);
    out += source.slice(from, match.index);
    from = end;
    TEST_MOD_RE.lastIndex = end;
  }
  return out + source.slice(from);
}

// `AppError::localized("key", …)` and the sync protocol's `localized("key", …)`,
// or the same with a `const NAME: &str = "key";` as the first argument.
const LOCALIZED_RE = /\blocalized(?:_with)?\(\s*"([A-Za-z0-9_.-]+)"/g;
const LOCALIZED_CONST_RE =
  /\blocalized(?:_with)?\(\s*(?:[a-z_]+::)*([A-Z][A-Z0-9_]*)\s*,/g;
const KEY_CONST_RE =
  /\bconst\s+([A-Z][A-Z0-9_]*)\s*:\s*&(?:'static\s+)?str\s*=\s*"([^"]+)"/g;

function emittedKeys(): Set<string> {
  const keys = new Set<string>();
  const consts = new Map<string, string>();
  const constRefs: string[] = [];
  for (const file of rustFiles(path.join(ROOT, "src-tauri/src"))) {
    const full = fs.readFileSync(file, "utf8");
    for (const match of full.matchAll(KEY_CONST_RE)) {
      consts.set(match[1], match[2]);
    }
    const text = withoutTestModules(full);
    for (const match of text.matchAll(LOCALIZED_RE)) keys.add(match[1]);
    for (const match of text.matchAll(LOCALIZED_CONST_RE)) {
      constRefs.push(match[1]);
    }
  }
  for (const name of constRefs) {
    const key = consts.get(name);
    if (key) keys.add(key);
  }
  return keys;
}

function lookup(tree: unknown, key: string): unknown {
  let node = tree;
  for (const part of key.split(".")) {
    if (!node || typeof node !== "object") return undefined;
    node = (node as Record<string, unknown>)[part];
  }
  return node;
}

const isTranslated = (key: string) =>
  Object.values(LOCALES).every((tree) => typeof lookup(tree, key) === "string");

describe("backend AppError::localized keys (CCS-089)", () => {
  const emitted = emittedKeys();
  const missing = [...emitted].filter((key) => !isTranslated(key)).sort();

  if (process.env.I18N_ALLOWLIST_WRITE === "1") {
    fs.writeFileSync(ALLOWLIST, `${JSON.stringify(missing, null, 2)}\n`);
  }
  const allowlist = JSON.parse(fs.readFileSync(ALLOWLIST, "utf8")) as string[];

  it("finds the backend keys", () => {
    expect(emitted.size).toBeGreaterThan(100);
    expect(emitted.has("sync.conflict.remote_changed")).toBe(true);
    expect(emitted.has("mcp.error.commandRequired")).toBe(true);
    // Emitted after `#[cfg(test)] pub(crate) mod tests_support { … }` in
    // codex_config.rs: production code past a test-support module counts.
    expect(emitted.has("provider.codex.config.official_auth_fallback")).toBe(
      true,
    );
    expect(emitted.has("codex.live.missing")).toBe(true);
  });

  it("strips only test module bodies, not code after them", () => {
    const source = [
      'fn a() { localized("keep.before", "", ""); }',
      "#[cfg(test)]",
      "#[allow(dead_code)]",
      "pub(crate) mod tests_support {",
      '    const S: &str = "}{"; let c = \'}\'; let r = r#"{"x"}"#;',
      "    // } stray brace in a comment",
      "    /* { nested /* } */ */",
      "    fn inner<'a>(x: &'a str) { if true { let _ = x; } }",
      '    fn t() { localized("drop.inside", "", ""); }',
      "}",
      "#[cfg(test)]",
      "mod declared;",
      'fn b() { localized("keep.after", "", ""); }',
      "#[cfg(test)]",
      'mod tests { fn t() { localized("drop.tests", "", ""); } }',
      'fn c() { localized("keep.last", "", ""); }',
    ].join("\n");
    const kept = withoutTestModules(source);
    expect(kept).toContain("keep.before");
    expect(kept).toContain("mod declared;");
    expect(kept).toContain("keep.after");
    expect(kept).toContain("keep.last");
    expect(kept).not.toContain("drop.inside");
    expect(kept).not.toContain("drop.tests");
  });

  it("every emitted key is translated in all four locales or allowlisted", () => {
    const allowed = new Set(allowlist);
    expect(missing.filter((key) => !allowed.has(key))).toEqual([]);
  });

  it("the allowlist only holds keys that are still emitted and untranslated", () => {
    const stale = allowlist.filter(
      (key) => !emitted.has(key) || isTranslated(key),
    );
    expect(stale).toEqual([]);
  });

  it("generic AppError codes are translated in all four locales", () => {
    const errorRs = fs.readFileSync(
      path.join(ROOT, "src-tauri/src/error.rs"),
      "utf8",
    );
    const codes = [...errorRs.matchAll(/=> "(errors\.[A-Za-z]+)"/g)]
      .map((m) => m[1])
      // A free-form message: rendered as its detail, never translated.
      .filter((code) => code !== "errors.message");
    expect(codes.length).toBeGreaterThan(10);
    expect(codes.filter((code) => !isTranslated(code))).toEqual([]);
  });
});
