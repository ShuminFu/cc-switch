import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  check,
  checkCatalogs,
  scanFile,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/check-backend-i18n.mjs";

type Hit = { kind: string; lit: string };
const kinds = (src: string, rel = "services/demo.rs") =>
  scanFile(rel, src).map((h: Hit) => h.kind);

const catalog = (lang: string): Record<string, string> =>
  JSON.parse(
    fs.readFileSync(
      path.resolve(__dirname, `../../src-tauri/locales/${lang}.json`),
      "utf8",
    ),
  );

/** Same placeholder fill as `crate::i18n::format_template`. */
const render = (tpl: string, args: Record<string, string>) =>
  tpl.replace(/\{([^{}]*)\}/g, (m, name: string) => args[name] ?? m);

describe("backend message localization (I18N-03)", () => {
  it("flags Chinese-only user-facing literals", () => {
    expect(
      kinds(`fn f() -> String { format!("打开文件夹失败: {e}") }`),
    ).toEqual(["flagged"]);
    expect(kinds(`Err(AppError::Config("无效的路径".into()))`)).toEqual([
      "flagged",
    ]);
    expect(
      kinds(`#[derive(Error)] enum E { #[error("网络错误: {0}")] N(String) }`),
    ).toEqual(["flagged"]);
  });

  it("ignores log text, tests, comments and allow markers", () => {
    expect(kinds(`log::warn!("读取失败: {e}");`)).toEqual(["log"]);
    expect(kinds(`// 打开失败\nlet a = 1;`)).toEqual([]);
    expect(
      kinds(`#[cfg(test)]\nmod tests { fn t() { let s = "中文"; } }`),
    ).toEqual(["test"]);
    expect(
      kinds(`let s = "中文"; // i18n-allow: matches upstream text`),
    ).toEqual(["allowed"]);
    expect(kinds(`Err("代理已停止 (Proxy is stopped)".into())`)).toEqual([
      "bilingual",
    ]);
    expect(kinds(`Err(crate::tr!("proxy.notRunning"))`)).toEqual([]);
  });

  it("flags hard-coded (two-language or English) messages in localized()", () => {
    expect(
      kinds(
        `AppError::localized("k", format!("失败: {e}"), format!("Failed: {e}"))`,
      ),
    ).toEqual(["flagged", "flagged"]);
    expect(kinds(`AppError::localized("k", "Failed")`)).toEqual(["flagged"]);
    expect(
      kinds(`AppError::localized("k", crate::tr!("proxy.notRunning", e))`),
    ).toEqual([]);
  });

  it("backend source has no Chinese-only user-facing literals", () => {
    expect(check()).toEqual([]);
  });

  it("backend catalogs share keys and placeholders, en has no Chinese", () => {
    expect(checkCatalogs()).toEqual([]);
  });

  it("renders an error in en and ja without Chinese", () => {
    const en = catalog("en");
    const ja = catalog("ja");
    const zh = catalog("zh");
    const args = { e: "EACCES" };
    expect(render(en["common.openFolderFailed"], args)).toBe(
      "Failed to open folder: EACCES",
    );
    expect(render(ja["common.openFolderFailed"], args)).toBe(
      "フォルダーを開けませんでした: EACCES",
    );
    expect(render(zh["common.openFolderFailed"], args)).toBe(
      "打开文件夹失败: EACCES",
    );
    // every ja entry is actually Japanese, not a copy of the Chinese text
    for (const [key, value] of Object.entries(ja)) {
      if (/[\u4e00-\u9fff]/.test(zh[key])) expect(value, key).not.toBe(zh[key]);
    }
  });
});
