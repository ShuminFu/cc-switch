#!/usr/bin/env node
// A11Y-01: every icon-only button needs an accessible name. Flags <Button
// size="icon" ...> / <IconButton ...> elements and plain <button> elements
// whose only child is an icon, when they carry no aria-label,
// aria-labelledby or title.
import fs from "node:fs";
import path from "node:path";

const root = path.resolve("src");
const files = [];
(function walk(dir) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p);
    else if (p.endsWith(".tsx")) files.push(p);
  }
})(root);

const NAMED = /\b(aria-label|aria-labelledby|title|label)=/;
const problems = [];
for (const file of files) {
  const src = fs.readFileSync(file, "utf8");
  // Opening tags of Button / button / IconButton (multi-line, no nested '>'
  // except inside {...} expressions, handled by a small scanner).
  const re = /<(Button|button|IconButton)\b/g;
  let m;
  while ((m = re.exec(src))) {
    let i = m.index + m[0].length;
    let depth = 0;
    for (; i < src.length; i++) {
      const c = src[i];
      if (c === "{") depth++;
      else if (c === "}") depth--;
      else if (c === ">" && depth === 0) break;
    }
    const open = src.slice(m.index, i + 1);
    if (open.endsWith("/>")) continue;
    const close = src.indexOf(`</${m[1]}>`, i);
    if (close < 0) continue;
    const body = src.slice(i + 1, close).trim();
    const iconOnly =
      /size=["']icon["']/.test(open) ||
      m[1] === "IconButton" ||
      /^(\{[^}]*\?\s*)?<[A-Z][A-Za-z0-9]*[^>]*\/>(\s*:\s*<[A-Z][A-Za-z0-9]*[^>]*\/>\s*\})?$/s.test(
        body,
      );
    const hasText = /[\p{L}\p{N}]/u.test(body.replace(/<[^>]*>/g, "").replace(/\{[^}]*\}/g, ""))
      || /\{\s*t\(/.test(body);
    if (iconOnly && !hasText && !NAMED.test(open) && !/\{\.\.\./.test(open)) {
      const line = src.slice(0, m.index).split("\n").length;
      problems.push(`${path.relative(process.cwd(), file)}:${line}`);
    }
  }
}
if (problems.length) {
  console.error(`Icon-only buttons without an accessible name (${problems.length}):`);
  for (const p of problems) console.error("  " + p);
  process.exit(1);
}
console.log(`icon-button labels: ok (${files.length} files checked)`);
