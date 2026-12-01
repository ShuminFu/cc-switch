// CCS-1039: number/date formatting follows the app language. Used by
// scripts/check-i18n.mjs: `toLocaleString()` / `toLocaleDateString()` /
// `toLocaleTimeString()` and `new Intl.*Format()` without a locale (or with
// `undefined`) format with the OS locale instead of the app language.
// Pass `appLocale()` (src/lib/intlFormat.ts) or use `useFormatters()`.
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const ts = require("typescript");

const LOCALE_METHODS = new Set([
  "toLocaleString",
  "toLocaleDateString",
  "toLocaleTimeString",
]);
const INTL_FORMATS = new Set([
  "NumberFormat",
  "DateTimeFormat",
  "RelativeTimeFormat",
  "ListFormat",
  "PluralRules",
]);

const noLocale = (args) =>
  !args ||
  args.length === 0 ||
  (ts.isIdentifier(args[0]) && args[0].text === "undefined");

/** `{ line, call }` for every formatting call without a locale. */
export function localeCallHits(fileName, text) {
  if (!/toLocale|Intl\./.test(text)) return [];
  const sf = ts.createSourceFile(
    fileName,
    text,
    ts.ScriptTarget.Latest,
    true,
    fileName.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
  );
  const hits = [];
  const visit = (node) => {
    let call = null;
    if (
      ts.isCallExpression(node) &&
      ts.isPropertyAccessExpression(node.expression) &&
      LOCALE_METHODS.has(node.expression.name.text) &&
      noLocale(node.arguments)
    ) {
      call = node.expression.name.text;
    } else if (
      (ts.isNewExpression(node) || ts.isCallExpression(node)) &&
      ts.isPropertyAccessExpression(node.expression) &&
      ts.isIdentifier(node.expression.expression) &&
      node.expression.expression.text === "Intl" &&
      INTL_FORMATS.has(node.expression.name.text) &&
      noLocale(node.arguments)
    ) {
      call = `Intl.${node.expression.name.text}`;
    }
    if (call) {
      const line = sf.getLineAndCharacterOfPosition(node.getStart()).line + 1;
      hits.push({ line, call });
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return hits;
}
