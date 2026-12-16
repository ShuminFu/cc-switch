import i18next from "i18next";
import { describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import { localizeAppError } from "@/lib/errors/appError";

// CCS-089 AC7: structured backend errors render in the selected UI language
// from the locale files, with their params, instead of the backend's
// "中文 (English)" text.

const instance = i18next.createInstance();
await instance.init({
  lng: "en",
  fallbackLng: "en",
  resources: {
    en: { translation: en },
    zh: { translation: zh },
    "zh-TW": { translation: zhTW },
    ja: { translation: ja },
  },
  interpolation: { escapeValue: false },
});

const tFor = (lng: string) => {
  const t = instance.getFixedT(lng);
  return (key: string, options?: Record<string, unknown>) =>
    t(key, options) as string;
};

// What `AppError::localized_with` sends for a relative data directory.
const dataDir = {
  code: "settings.errors.dataDirNotAbsolute",
  message:
    "数据目录必须是绝对路径: rel/dir (The data directory must be an absolute path: rel/dir)",
  params: {
    zh: "数据目录必须是绝对路径: rel/dir",
    en: "The data directory must be an absolute path: rel/dir",
    path: "rel/dir",
  },
};

// A generic variant (`AppError::Database`).
const database = {
  code: "errors.database",
  message: "数据库错误: disk I/O error",
  params: { detail: "disk I/O error" },
};

describe("structured backend errors in four languages", () => {
  it.each([
    ["en", "The data directory must be an absolute path: rel/dir"],
    ["zh", "数据目录必须是绝对路径: rel/dir"],
    ["zh-TW", "資料目錄必須是絕對路徑: rel/dir"],
    ["ja", "データディレクトリは絶対パスである必要があります: rel/dir"],
  ])("a localized error with params renders in %s", (lng, expected) => {
    expect(localizeAppError(dataDir, tFor(lng))).toBe(expected);
  });

  it.each([
    ["en", "Database error: disk I/O error"],
    ["zh", "数据库错误: disk I/O error"],
    ["zh-TW", "資料庫錯誤: disk I/O error"],
    ["ja", "データベースエラー: disk I/O error"],
  ])("a generic AppError renders in %s", (lng, expected) => {
    expect(localizeAppError(database, tFor(lng))).toBe(expected);
  });
});
