#!/usr/bin/env node
// A11Y-02: every <DialogContent> needs a <DialogDescription> (it may be
// visually hidden with className="sr-only"). Silencing the Radix warning with
// aria-describedby={undefined} is not allowed.
// A11Y-03: the same applies to raw Radix <DialogPrimitive.Content> (used by
// FullScreenPanel), which must render a <DialogPrimitive.Description>.
import fs from "node:fs";
import path from "node:path";

const VARIANTS = [
  { open: "DialogContent", desc: "DialogDescription" },
  { open: "DialogPrimitive.Content", desc: "DialogPrimitive.Description" },
];

export function findDialogProblems(src) {
  return VARIANTS.flatMap((v) => findProblemsFor(src, v.open, v.desc)).sort(
    (a, b) => a.line - b.line,
  );
}

function esc(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function findProblemsFor(src, openTag, descTag) {
  const problems = [];
  const re = new RegExp(`<${esc(openTag)}\\b`, "g");
  let m;
  while ((m = re.exec(src))) {
    // end of the opening tag (skip '>' inside {...})
    let i = m.index + m[0].length;
    let depth = 0;
    for (; i < src.length; i++) {
      const c = src[i];
      if (c === "{") depth++;
      else if (c === "}") depth--;
      else if (c === ">" && depth === 0) break;
    }
    const open = src.slice(m.index, i + 1);
    const line = src.slice(0, m.index).split("\n").length;
    if (/aria-describedby=\{\s*undefined\s*\}/.test(open)) {
      problems.push({ line, reason: "aria-describedby={undefined}" });
      continue;
    }
    // find the matching close tag, honouring nested DialogContent
    let nest = 1;
    let j = i + 1;
    const tag = new RegExp(`<\\/?${esc(openTag)}\\b`, "g");
    tag.lastIndex = j;
    let t;
    while (nest > 0 && (t = tag.exec(src))) {
      nest += t[0].startsWith("</") ? -1 : 1;
      j = t.index;
    }
    const body = src.slice(i + 1, j);
    if (!new RegExp(`<${esc(descTag)}\\b`).test(body)) {
      problems.push({ line, reason: `no <${descTag}>` });
    }
  }
  return problems;
}

function walk(dir, files = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, files);
    else if (p.endsWith(".tsx")) files.push(p);
  }
  return files;
}

export function scan(root = path.resolve("src")) {
  const out = [];
  let dialogs = 0;
  for (const file of walk(root)) {
    // the primitive itself
    if (file.endsWith(path.join("components", "ui", "dialog.tsx"))) continue;
    const src = fs.readFileSync(file, "utf8");
    dialogs += (
      src.match(/<DialogContent\b|<DialogPrimitive\.Content\b/g) || []
    ).length;
    for (const p of findDialogProblems(src)) {
      out.push(`${path.relative(process.cwd(), file)}:${p.line} ${p.reason}`);
    }
  }
  return { problems: out, dialogs };
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) ===
    path.resolve(new URL(import.meta.url).pathname)
) {
  const { problems, dialogs } = scan();
  if (problems.length) {
    console.error(`Dialogs without a description (${problems.length}):`);
    for (const p of problems) console.error("  " + p);
    process.exit(1);
  }
  console.log(`dialog descriptions: ok (${dialogs} dialogs checked)`);
}
