import { describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import ja from "@/i18n/locales/ja.json";

/**
 * UX-20: local routing and takeover use one term per locale (docs/glossary.md).
 * The outbound proxy keeps "proxy" wording, so only the avoided local-routing
 * and takeover terms are checked here.
 */
const AVOID: Record<string, { strings: unknown; terms: RegExp }> = {
  en: {
    strings: en,
    terms: /proxy takeover|local proxy|proxy server/i,
  },
  zh: { strings: zh, terms: /本地代理|代理接管|代理服务器/ },
  "zh-TW": { strings: zhTW, terms: /本地代理|本機代理|代理接管/ },
  ja: {
    strings: ja,
    terms: /ローカルプロキシ|テイクオーバー|プロキシ引き継ぎ|プロキシサーバー/,
  },
};

function flatten(
  value: unknown,
  prefix = "",
  out: Array<[string, string]> = [],
) {
  if (typeof value === "string") out.push([prefix, value]);
  else if (value && typeof value === "object")
    for (const [k, v] of Object.entries(value))
      flatten(v, prefix ? `${prefix}.${k}` : k, out);
  return out;
}

describe("glossary terminology (UX-20)", () => {
  for (const [locale, { strings, terms }] of Object.entries(AVOID)) {
    it(`${locale} uses the glossary terms for local routing and takeover`, () => {
      const offending = flatten(strings)
        // 出站代理设置（扫描本机上的 Clash 等代理软件）本就是「代理」
        .filter(([key]) => !key.startsWith("settings.globalProxy."))
        .filter(([, text]) => terms.test(text))
        .map(([key, text]) => `${key}: ${text}`);
      expect(offending).toEqual([]);
    });
  }
});
