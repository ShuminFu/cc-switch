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

/** Production code only: drop the trailing `#[cfg(test)] mod …` block. */
function withoutTestModule(source: string): string {
  const match = /#\[cfg\(test\)\]\s*(pub(\(crate\))?\s+)?mod\s+\w+/.exec(
    source,
  );
  return match ? source.slice(0, match.index) : source;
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
    const text = withoutTestModule(full);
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
