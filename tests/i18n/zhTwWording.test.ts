import { describe, expect, it } from "vitest";
import {
  ALLOWLIST,
  MAINLAND_TERMS,
  SIMPLIFIED_CHARS,
  check,
  checkCatalog,
  findIssues,
  staleAllowlist,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/check-zh-tw.mjs";

type Issue = { term: string; suggestion: string };
const terms = (value: string, allowed: string[] = []) =>
  findIssues(value, allowed).map((i: Issue) => i.term);

describe("zh-TW wording check (I18N-04)", () => {
  it("flags Simplified-only characters", () => {
    expect(terms("设置失败")).toEqual(["设", "败"]);
    expect(terms("这个文件")).toEqual(["这", "个"]);
  });

  it("flags mainland terms written in Traditional characters, with the Taiwan form", () => {
    expect(findIssues("請點擊設置按鈕")).toEqual([
      { term: "設置", suggestion: "設定" },
      { term: "點擊", suggestion: "點選" },
    ]);
    expect(terms("會話逾時")).toEqual(["會話"]);
    expect(terms("讀取默認數據")).toEqual(["默認", "數據"]);
  });

  it("flags OpenCC over-conversions and non-Taiwan variant characters", () => {
    expect(terms("需要管理員許可權")).toEqual(["許可權"]);
    expect(terms("沿着這裏")).toEqual(["着", "裏"]);
    expect(terms("當前平臺")).toEqual(["當前", "臺"]);
  });

  it("accepts Taiwan wording, code and placeholders", () => {
    expect(terms("儲存設定失敗：{e}")).toEqual([]);
    expect(terms("目前工作階段：{{name}}，請點選「重試」")).toEqual([]);
    expect(terms("Session ID: {{sessionId}}")).toEqual([]);
  });

  it("allows listed phrases and per-entry allowlisted terms", () => {
    expect(terms("刪除登錄檔值失敗")).toEqual([]);
    expect(terms("現代響應式設計")).toEqual([]);
    expect(terms("重新啟動用戶端")).toEqual([]);
    expect(terms("目錄內存放檔案")).toEqual(["內存"]);
    expect(terms("目錄內存放檔案", ["內存"])).toEqual([]);
    for (const entry of ALLOWLIST) {
      expect(entry.reason.length).toBeGreaterThan(0);
      expect(entry.term.length).toBeGreaterThan(0);
    }
  });

  it("reports catalog entries by file and key, including nested keys", () => {
    expect(
      checkCatalog("src/i18n/locales/zh-TW.json", {
        a: { b: "打開設置" },
        c: "開啟設定",
      }),
    ).toEqual([
      'src/i18n/locales/zh-TW.json "a.b": "設置" -> 設定',
      'src/i18n/locales/zh-TW.json "a.b": "打開" -> 開啟',
    ]);
  });

  it("reports allowlist entries that no longer match", () => {
    expect(staleAllowlist({})).toHaveLength(ALLOWLIST.length);
  });

  it("keeps its term list Traditional and free of duplicates", () => {
    for (const [term, suggestion] of MAINLAND_TERMS as Map<string, string>) {
      expect(terms(suggestion)).toEqual([]);
      expect(
        [...term].some((ch) => (SIMPLIFIED_CHARS as string).includes(ch)),
      ).toBe(false);
    }
    expect(new Set(SIMPLIFIED_CHARS as string).size).toBe(
      (SIMPLIFIED_CHARS as string).length,
    );
  });

  it("passes on the shipped zh-TW catalogs", () => {
    expect(check()).toEqual([]);
  });
});
