#!/usr/bin/env node
// A11Y-04: every form control (Switch, Checkbox, SelectTrigger, Input,
// Textarea, <input>, <textarea>) needs an accessible name. A control counts
// as labelled when its opening tag has aria-label, aria-labelledby or a
// spread ({...props}), when it sits directly inside a <FormControl> (which
// wires FormLabel's htmlFor), when it is nested in a <label> element, when it
// has an id that a htmlFor in the same file points at, or when its id is a
// plain identifier (an id handed in by the caller, whose label points at it).
// type="hidden" inputs are skipped.
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

const CONTROLS = ["Switch", "Checkbox", "SelectTrigger", "Input", "Textarea", "input", "textarea"];
const NAMED = /\b(aria-label|aria-labelledby)=|\{\.\.\./;

function openingTag(src, start) {
  let i = start;
  let depth = 0;
  for (; i < src.length; i++) {
    const c = src[i];
    if (c === "{") depth++;
    else if (c === "}") depth--;
    else if (c === ">" && depth === 0) break;
  }
  return src.slice(start, i + 1);
}

function insideLabel(src, index) {
  const before = src.slice(0, index);
  const open = Math.max(before.lastIndexOf("<label"), before.lastIndexOf("<Label"));
  if (open < 0) return false;
  const close = Math.max(before.lastIndexOf("</label>"), before.lastIndexOf("</Label>"));
  if (close > open) return false;
  // <Label htmlFor="..."> sitting before the control is a sibling label,
  // not a wrapping one, unless it is still open.
  const tag = openingTag(src, open);
  return !tag.endsWith("/>");
}

/** Returns the 1-based line numbers of unlabelled controls in `src`. */
export function findUnlabelled(src) {
  const problems = [];
  const htmlFor = new Set(
    [...src.matchAll(/htmlFor=(?:"([^"]+)"|\{`([^`]+)`\}|\{([^}]+)\})/g)].map(
      (m) => (m[1] ?? m[2] ?? m[3]).trim(),
    ),
  );
  const re = new RegExp(`<(${CONTROLS.join("|")})\\b`, "g");
  let m;
  while ((m = re.exec(src))) {
    const open = openingTag(src, m.index);
    if (NAMED.test(open)) continue;
    if (/\btype=["']hidden["']/.test(open)) continue;
    if (/\bid=\{[A-Za-z_$][\w$]*\}/.test(open)) continue;
    const id = /\bid=(?:"([^"]+)"|\{`([^`]+)`\}|\{([^}]+)\})/.exec(open);
    if (id && htmlFor.has((id[1] ?? id[2] ?? id[3]).trim())) continue;
    const before = src.slice(0, m.index).trimEnd();
    if (before.endsWith("<FormControl>")) continue;
    if (insideLabel(src, m.index)) continue;
    problems.push(src.slice(0, m.index).split("\n").length);
  }
  return problems;
}

export function check(root = path.resolve("src")) {
  const files = [];
  (function walk(dir) {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else if (p.endsWith(".tsx") && !p.includes(`${path.sep}ui${path.sep}`)) files.push(p);
    }
  })(root);
  const problems = [];
  for (const file of files) {
    for (const line of findUnlabelled(fs.readFileSync(file, "utf8"))) {
      problems.push(`${path.relative(process.cwd(), file)}:${line}`);
    }
  }
  return { files: files.length, problems };
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  const { files, problems } = check();
  if (problems.length) {
    console.error(`Form controls without an accessible name (${problems.length}):`);
    for (const p of problems) console.error("  " + p);
    process.exit(1);
  }
  console.log(`form-control labels: ok (${files} files checked)`);
}
