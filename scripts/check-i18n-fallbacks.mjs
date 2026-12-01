#!/usr/bin/env node
// I18N-02: locale files are the only source of truth for UI strings.
// Flags inline fallbacks on t() calls:
//   t("static.key", "fallback")            positional default
//   t("static.key", { defaultValue: … })   defaultValue option
//   t("static.key") || "fallback"          (also ??)
//   t(dynamicKey, { defaultValue: "中文" }) CJK default on a dynamic key
// A dynamic key (template literal / variable) may keep a non-CJK
// defaultValue that passes the raw id through (e.g. an unknown check id).
// Preset/template `defaultValue` fields that are not t() options are not
// i18n and are not inspected.
import fs from "node:fs";
import path from "node:path";
import url from "node:url";
import { createRequire } from "node:module";

const root = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), "..");
const ts = createRequire(import.meta.url)("typescript");
const CJK = /[぀-ヿ㐀-鿿豈-﫿]/;

function walk(dir, files = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, files);
    else if (/\.(ts|tsx)$/.test(e.name)) files.push(p);
  }
  return files;
}

const isT = (callee) =>
  (ts.isIdentifier(callee) && callee.text === "t") ||
  (ts.isPropertyAccessExpression(callee) && callee.name.text === "t");
const isStringish = (n) =>
  ts.isStringLiteral(n) ||
  ts.isNoSubstitutionTemplateLiteral(n) ||
  ts.isTemplateExpression(n);
const isStaticKey = (n) =>
  ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n);

export function findFallbacks(source, fileName = "x.tsx") {
  const sf = ts.createSourceFile(
    fileName,
    source,
    ts.ScriptTarget.Latest,
    true,
    fileName.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
  );
  const found = [];
  const report = (node, reason) =>
    found.push({
      line: sf.getLineAndCharacterOfPosition(node.getStart()).line + 1,
      reason,
    });
  (function visit(node) {
    if (ts.isCallExpression(node) && isT(node.expression) && node.arguments.length) {
      const [key, second] = node.arguments;
      const staticKey = isStaticKey(key);
      if (second && isStringish(second)) {
        report(node, "positional fallback");
      } else if (second && ts.isObjectLiteralExpression(second)) {
        const dv = second.properties.find(
          (p) => p.name && ts.isIdentifier(p.name) && p.name.text === "defaultValue",
        );
        if (dv) {
          const init = ts.isPropertyAssignment(dv) ? dv.initializer : null;
          if (staticKey) report(node, "defaultValue on a static key");
          else if (!init || CJK.test(init.getText())) {
            report(node, "CJK / opaque defaultValue on a dynamic key");
          }
        }
      }
      const parent = node.parent;
      if (
        staticKey &&
        parent &&
        ts.isBinaryExpression(parent) &&
        parent.left === node &&
        (parent.operatorToken.kind === ts.SyntaxKind.BarBarToken ||
          parent.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken) &&
        isStringish(parent.right)
      ) {
        report(node, "|| / ?? string fallback");
      }
    }
    ts.forEachChild(node, visit);
  })(sf);
  return found;
}

// I18N-04: user-facing text in plain .ts modules (zod messages, thrown
// errors, error classification) must come from the catalogs too. Data tables
// (presets, vendor lists, icon metadata), tests and log calls are exempt; a
// deliberate literal is marked with a `// i18n-allow-cjk: <reason>` comment
// on the same or the previous line.
const CJK_EXEMPT_DIRS = ["src/config/", "src/icons/", "src/i18n/"];
const ALLOW_MARKER = /\/\/\s*i18n-allow-cjk\b/;

function isLogCall(node) {
  for (let p = node.parent; p && !ts.isSourceFile(p); p = p.parent) {
    if (ts.isCallExpression(p)) {
      return /^(logger|console)\.\w+$/.test(p.expression.getText());
    }
  }
  return false;
}

export function findCjkLiterals(source, fileName = "x.ts") {
  const sf = ts.createSourceFile(fileName, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const lines = source.split("\n");
  const found = [];
  (function visit(node) {
    if (
      (ts.isStringLiteral(node) ||
        ts.isNoSubstitutionTemplateLiteral(node) ||
        ts.isTemplateExpression(node)) &&
      CJK.test(node.getText()) &&
      !isLogCall(node)
    ) {
      const line = sf.getLineAndCharacterOfPosition(node.getStart()).line;
      const allowed =
        ALLOW_MARKER.test(lines[line] ?? "") ||
        ALLOW_MARKER.test(lines[line - 1] ?? "");
      if (!allowed) found.push({ line: line + 1, reason: "CJK literal in .ts" });
      return;
    }
    ts.forEachChild(node, visit);
  })(sf);
  return found;
}

export function cjkLiteralTargets(files) {
  return files.filter((file) => {
    const rel = path.relative(root, file).split(path.sep).join("/");
    return (
      rel.endsWith(".ts") &&
      !rel.endsWith(".d.ts") &&
      !/\.test\.ts$/.test(rel) &&
      !CJK_EXEMPT_DIRS.some((dir) => rel.startsWith(dir))
    );
  });
}

export function check() {
  const problems = [];
  const files = walk(path.join(root, "src"));
  for (const file of files) {
    const rel = path.relative(root, file);
    for (const f of findFallbacks(fs.readFileSync(file, "utf8"), file)) {
      problems.push(`${rel}:${f.line} ${f.reason}`);
    }
  }
  for (const file of cjkLiteralTargets(files)) {
    const rel = path.relative(root, file);
    for (const f of findCjkLiterals(fs.readFileSync(file, "utf8"), file)) {
      problems.push(`${rel}:${f.line} ${f.reason}`);
    }
  }
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  const problems = check();
  if (problems.length) {
    console.error(`Inline i18n fallbacks (${problems.length}); put the text in src/i18n/locales/*.json instead:`);
    for (const p of problems) console.error("  " + p);
    process.exit(1);
  }
  console.log("i18n fallbacks: none");
}
