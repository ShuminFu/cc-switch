import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Guards the frontend <-> backend IPC contract by parsing source text:
 * - every `invoke("<name>")` in `src` targets a command registered in
 *   `tauri::generate_handler!` (`src-tauri/src/lib.rs`);
 * - every key of a literal `invoke` payload object is a parameter of that
 *   command, and every required (non-`Option`) parameter is passed;
 * - every MSW `http://tauri.local/<name>` handler mocks a registered command.
 *
 * A typo, a renamed/removed command or a wrong payload key otherwise only
 * fails at runtime ("command not found" / "missing required key").
 * Parsing is heuristic: Rust signatures it cannot read are reported, not
 * failed, and calls with a non-literal or spread payload only get the
 * command-name check.
 */

const REPO_ROOT = path.resolve(__dirname, "..", "..");
const SRC_DIR = path.join(REPO_ROOT, "src");
const TESTS_DIR = path.join(REPO_ROOT, "tests");
const RUST_SRC_DIR = path.join(REPO_ROOT, "src-tauri", "src");
const LIB_RS = path.join(RUST_SRC_DIR, "lib.rs");

/** Parameter types Tauri injects instead of reading them from the payload. */
const INJECTED_PARAM_TYPE =
  /^(?:tauri::)?(?:State|AppHandle|Window|WebviewWindow|Webview|ipc::Channel|Channel|ipc::Request|Request)\b/;

interface Location {
  file: string;
  line: number;
}

interface CommandParam {
  key: string;
  optional: boolean;
}

interface CommandSignature extends Location {
  params: CommandParam[];
}

interface Unparseable extends Location {
  name: string;
  reason: string;
}

interface InvokeCall extends Location {
  command: string;
  /** Top-level keys of a literal payload; null when the payload is not checkable. */
  keys: string[] | null;
}

interface MswHandler extends Location {
  command: string;
}

type Lang = "rust" | "ts";

const rel = (file: string) => path.relative(REPO_ROOT, file);

const loc = (l: Location) => `${l.file}:${l.line}`;

const lineAt = (text: string, index: number) =>
  text.slice(0, index).split("\n").length;

const listFiles = (dir: string, extensions: readonly string[]): string[] =>
  fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) return listFiles(full, extensions);
    return extensions.includes(path.extname(entry.name)) ? [full] : [];
  });

const OPENERS: Record<string, string> = { "(": ")", "[": "]", "{": "}" };

/**
 * If a comment (or, for TS, a string / template literal) starts at `i`,
 * returns the index just past it; otherwise -1. Rust quotes are not skipped:
 * the scanned Rust snippets (handler list, parameter lists, attributes) hold
 * no string literals with brackets, but do hold lifetimes such as `'_`.
 */
function skipNonCode(text: string, i: number, lang: Lang): number {
  const ch = text[i];
  const next = text[i + 1];
  if (ch === "/" && next === "/") {
    const end = text.indexOf("\n", i);
    return end === -1 ? text.length : end;
  }
  if (ch === "/" && next === "*") {
    const end = text.indexOf("*/", i + 2);
    return end === -1 ? text.length : end + 2;
  }
  if (lang === "rust") return -1;
  if (ch === '"' || ch === "'") {
    let j = i + 1;
    while (j < text.length && text[j] !== ch && text[j] !== "\n") {
      j += text[j] === "\\" ? 2 : 1;
    }
    return j + 1;
  }
  if (ch === "`") {
    let j = i + 1;
    while (j < text.length && text[j] !== "`") {
      if (text[j] === "\\") {
        j += 2;
      } else if (text[j] === "$" && text[j + 1] === "{") {
        const end = matchBracket(text, j + 1, lang);
        if (end === -1) return text.length;
        j = end;
      } else {
        j += 1;
      }
    }
    return j + 1;
  }
  return -1;
}

/** Index just past the bracket closing the one at `open`; -1 when unbalanced. */
function matchBracket(text: string, open: number, lang: Lang): number {
  const stack: string[] = [];
  let i = open;
  while (i < text.length) {
    const skipped = skipNonCode(text, i, lang);
    if (skipped !== -1) {
      i = skipped;
      continue;
    }
    const ch = text[i];
    if (ch in OPENERS) {
      stack.push(OPENERS[ch]);
    } else if (ch === ")" || ch === "]" || ch === "}") {
      if (stack.pop() !== ch) return -1;
      if (stack.length === 0) return i + 1;
    }
    i += 1;
  }
  return -1;
}

/**
 * Splits at commas not nested in (), [] or {} -- nor, for Rust, in <>, where
 * generics such as `HashMap<String, String>` appear in parameter types.
 */
function splitTopLevel(text: string, lang: Lang): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  let i = 0;
  while (i < text.length) {
    const skipped = skipNonCode(text, i, lang);
    if (skipped !== -1) {
      i = skipped;
      continue;
    }
    const ch = text[i];
    if ("([{".includes(ch) || (lang === "rust" && ch === "<")) {
      depth += 1;
    } else if (
      ")]}".includes(ch) ||
      (lang === "rust" && ch === ">" && text[i - 1] !== "-")
    ) {
      depth -= 1;
    } else if (ch === "," && depth === 0) {
      parts.push(text.slice(start, i));
      start = i + 1;
    }
    i += 1;
  }
  parts.push(text.slice(start));
  return parts.map((part) => part.trim()).filter(Boolean);
}

/** Tauri's default argument renaming (heck `to_lower_camel_case`). */
const toCamelCase = (name: string) =>
  name
    .replace(/^_+/, "")
    .replace(/_+([A-Za-z0-9])/g, (_, c: string) => c.toUpperCase())
    .replace(/^[A-Z]/, (c) => c.toLowerCase());

/** Tauri's `rename_all = "snake_case"` renaming (heck `to_snake_case`). */
const toSnakeCase = (name: string) =>
  name
    .replace(/^_+/, "")
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/_+/g, "_")
    .toLowerCase();

/** Drops TS comments, keeping string and template literals intact. */
function stripTsComments(text: string): string {
  let out = "";
  let i = 0;
  while (i < text.length) {
    const end = skipNonCode(text, i, "ts");
    if (end === -1) {
      out += text[i];
      i += 1;
      continue;
    }
    // skipNonCode only stops on a comment (starts with "/") or a literal.
    out += text[i] === "/" ? " " : text.slice(i, end);
    i = end;
  }
  return out;
}

const stripRustComments = (text: string) =>
  text.replace(/\/\*[\s\S]*?\*\//g, " ").replace(/\/\/[^\n]*/g, " ");

const stripRustAttributes = (text: string) => {
  let out = text.trim();
  while (out.startsWith("#[")) {
    const end = matchBracket(out, 1, "rust");
    if (end === -1) break;
    out = out.slice(end).trim();
  }
  return out;
};

function parseRegisteredCommands(): Map<string, Location> {
  const text = fs.readFileSync(LIB_RS, "utf8");
  const marker = "tauri::generate_handler!";
  const start = text.indexOf(marker);
  if (start === -1) throw new Error(`${marker} not found in ${rel(LIB_RS)}`);
  const open = text.indexOf("[", start);
  const close = matchBracket(text, open, "rust");
  if (close === -1) throw new Error(`unbalanced ${marker} in ${rel(LIB_RS)}`);

  const registered = new Map<string, Location>();
  // Comments and `#[cfg(...)]` attributes are blanked in place so match
  // offsets still map to lines.
  const blank = (s: string) => s.replace(/[^\n]/g, " ");
  const body = text
    .slice(open + 1, close - 1)
    .replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\/|#\[[^\]]*\]/g, blank);
  for (const entry of body.matchAll(/[A-Za-z_][\w:]*/g)) {
    registered.set(entry[0].split("::").pop()!, {
      file: rel(LIB_RS),
      line: lineAt(text, open + 1 + entry.index!),
    });
  }
  return registered;
}

function parseRustCommands(): {
  signatures: Map<string, CommandSignature[]>;
  unparseable: Unparseable[];
} {
  const signatures = new Map<string, CommandSignature[]>();
  const unparseable: Unparseable[] = [];
  const attribute = /^[ \t]*#\[tauri::command\b([^\]]*)\]/gm;

  for (const file of listFiles(RUST_SRC_DIR, [".rs"])) {
    const text = fs.readFileSync(file, "utf8");
    for (const attr of text.matchAll(attribute)) {
      const keepSnakeCase = /rename_all\s*=\s*"snake_case"/.test(attr[1]);
      const where = { file: rel(file), line: lineAt(text, attr.index!) };
      const fnPattern = /\bfn\s+([A-Za-z_]\w*)/g;
      fnPattern.lastIndex = attr.index! + attr[0].length;
      const fnMatch = fnPattern.exec(text);
      if (!fnMatch) {
        unparseable.push({ ...where, name: "?", reason: "no fn found" });
        continue;
      }
      const name = fnMatch[1];
      const open = text.indexOf("(", fnMatch.index + fnMatch[0].length);
      const close = open === -1 ? -1 : matchBracket(text, open, "rust");
      if (close === -1) {
        unparseable.push({ ...where, name, reason: "unbalanced parameters" });
        continue;
      }

      const params: CommandParam[] = [];
      let parsed = true;
      const paramList = stripRustComments(text.slice(open + 1, close - 1));
      for (const raw of splitTopLevel(paramList, "rust")) {
        const param = stripRustAttributes(raw);
        const match = /^(?:mut\s+)?([A-Za-z_]\w*)\s*:\s*([\s\S]+)$/.exec(param);
        if (!match) {
          unparseable.push({ ...where, name, reason: `parameter "${param}"` });
          parsed = false;
          break;
        }
        const type = match[2].replace(/\s+/g, " ").trim();
        if (INJECTED_PARAM_TYPE.test(type)) continue;
        params.push({
          key: keepSnakeCase ? toSnakeCase(match[1]) : toCamelCase(match[1]),
          optional: /^(?:(?:std::)?option::)?Option\s*</.test(type),
        });
      }
      if (!parsed) continue;

      // cfg-gated variants of one command each contribute a signature.
      const list = signatures.get(name) ?? [];
      list.push({ ...where, params });
      signatures.set(name, list);
    }
  }
  return { signatures, unparseable };
}

/** Whether `index` sits after a `//` on its line or on a JSDoc `*` line. */
function isInLineComment(text: string, index: number): boolean {
  const lineStart = text.lastIndexOf("\n", index - 1) + 1;
  const prefix = text.slice(lineStart, index);
  return /^\s*\*/.test(prefix) || /(^|[^:])\/\//.test(prefix);
}

/**
 * Top-level keys of the object literal `{...}`. `keys` is null when they
 * cannot be checked: on a spread (by design), or on a member the parser
 * cannot read (computed key, getter, ...), which `unreadable` then holds.
 */
function objectLiteralKeys(literal: string): {
  keys: string[] | null;
  unreadable?: string;
} {
  const keys: string[] = [];
  const body = stripTsComments(literal.slice(1, -1));
  for (const member of splitTopLevel(body, "ts")) {
    if (member.startsWith("...")) return { keys: null };
    const match = /^(["']?)([A-Za-z_$][\w$]*)\1\s*(?::|\(|$)/.exec(member);
    if (!match) return { keys: null, unreadable: member };
    keys.push(match[2]);
  }
  return { keys };
}

const skipSpace = (text: string, i: number) => {
  while (/\s/.test(text[i] ?? "")) i += 1;
  return i;
};

function parseInvokeCalls(): {
  calls: InvokeCall[];
  dynamic: Location[];
  unreadable: Unparseable[];
} {
  const calls: InvokeCall[] = [];
  const dynamic: Location[] = [];
  const unreadable: Unparseable[] = [];
  const files = listFiles(SRC_DIR, [".ts", ".tsx"]).filter(
    (file) => !/\.(test|spec)\.tsx?$/.test(file),
  );

  for (const file of files) {
    const text = fs.readFileSync(file, "utf8");
    for (const match of text.matchAll(/\binvoke\b/g)) {
      const start = match.index!;
      if (isInLineComment(text, start)) continue;
      let i = skipSpace(text, start + match[0].length);
      if (text[i] === "<") {
        // Type argument, e.g. invoke<Record<string, Provider>>(...)
        let depth = 0;
        for (; i < text.length; i += 1) {
          if (text[i] === "<") depth += 1;
          else if (text[i] === ">" && text[i - 1] !== "=") depth -= 1;
          if (depth === 0) break;
        }
        i = skipSpace(text, i + 1);
      }
      if (text[i] !== "(") continue; // import specifier, identifier, ...

      const location = { file: rel(file), line: lineAt(text, start) };
      const name = /^\(\s*(["'])([A-Za-z0-9_]+)\1/.exec(text.slice(i));
      if (!name) {
        dynamic.push(location);
        continue;
      }

      let keys: string[] | null = null;
      let j = skipSpace(text, i + name[0].length);
      if (text[j] === ")") {
        keys = [];
      } else if (text[j] === ",") {
        j = skipSpace(text, j + 1);
        if (text[j] === ")") {
          keys = [];
        } else if (text[j] === "{") {
          const end = matchBracket(text, j, "ts");
          const after = end === -1 ? "" : text.slice(skipSpace(text, end));
          // `{...})` and `{...} as T` are literal payloads; `cond ? {...} : x` is not.
          if (/^(?:\)|,|as\b|satisfies\b)/.test(after)) {
            const literal = objectLiteralKeys(text.slice(j, end));
            keys = literal.keys;
            if (literal.unreadable !== undefined) {
              unreadable.push({
                ...location,
                name: name[2],
                reason: `payload member "${literal.unreadable}"`,
              });
            }
          }
        }
      }
      calls.push({ ...location, command: name[2], keys });
    }
  }
  return { calls, dynamic, unreadable };
}

function parseMswHandlers(): MswHandler[] {
  const handlers: MswHandler[] = [];
  const ownDir = path.join(TESTS_DIR, "ipc") + path.sep;
  const endpoint =
    /(?:\$\{TAURI_ENDPOINT\}|http:\/\/tauri\.local)\/([A-Za-z0-9_]+)/g;
  for (const file of listFiles(TESTS_DIR, [".ts", ".tsx"])) {
    if (file.startsWith(ownDir)) continue;
    const text = fs.readFileSync(file, "utf8");
    for (const match of text.matchAll(endpoint)) {
      handlers.push({
        file: rel(file),
        line: lineAt(text, match.index!),
        command: match[1],
      });
    }
  }
  return handlers;
}

const registered = parseRegisteredCommands();
const { signatures, unparseable } = parseRustCommands();
const { calls, dynamic, unreadable: unreadablePayloads } = parseInvokeCalls();
const mswHandlers = parseMswHandlers();

describe("frontend <-> backend IPC command contract", () => {
  it("parses the registered commands, their signatures and the invoke() calls", () => {
    // Parser sanity floors: they only catch a parser that silently matches
    // (almost) nothing. They are not a command count, so deleting or adding
    // commands must not require touching them.
    expect(registered.size).toBeGreaterThanOrEqual(200);
    const resolved = [...registered.keys()].filter((name) =>
      signatures.has(name),
    );
    expect(resolved.length).toBeGreaterThanOrEqual(200);
    expect(calls.length).toBeGreaterThanOrEqual(150);

    // Parser blind spots are reported for a manual look, not failed.
    const blindSpots = [
      ...unparseable.map(
        (u) =>
          `unparseable #[tauri::command] ${u.name} (${loc(u)}): ${u.reason}`,
      ),
      ...[...registered.keys()]
        .filter((name) => !signatures.has(name))
        .map((name) => `no #[tauri::command] signature found for ${name}`),
      ...dynamic.map((d) => `invoke() with a non-literal command at ${loc(d)}`),
      ...unreadablePayloads.map(
        (u) =>
          `invoke("${u.name}") payload keys not checked (${loc(u)}): ${u.reason}`,
      ),
    ];
    if (blindSpots.length > 0) console.info(blindSpots.join("\n"));
  });

  it("only invokes registered commands", () => {
    const unknown = calls
      .filter((call) => !registered.has(call.command))
      .map(
        (call) => `${loc(call)} invoke("${call.command}") is not registered`,
      );
    expect(unknown).toEqual([]);
  });

  it("passes only declared parameters and every required one", () => {
    const problems: string[] = [];
    for (const call of calls) {
      const defs = signatures.get(call.command);
      if (!call.keys || !defs || !registered.has(call.command)) continue;
      const declared = new Set(
        defs.flatMap((def) => def.params.map((p) => p.key)),
      );
      const passed = new Set(call.keys);
      for (const key of passed) {
        if (!declared.has(key)) {
          problems.push(
            `${loc(call)} invoke("${call.command}") passes unknown key "${key}" (declared: ${[...declared].join(", ") || "none"}; ${loc(defs[0])})`,
          );
        }
      }
      for (const key of declared) {
        const required = defs.every((def) =>
          def.params.some((p) => p.key === key && !p.optional),
        );
        if (required && !passed.has(key)) {
          problems.push(
            `${loc(call)} invoke("${call.command}") is missing required key "${key}" (${loc(defs[0])})`,
          );
        }
      }
    }
    expect(problems).toEqual([]);
  });

  it("only mocks registered commands in MSW handlers", () => {
    expect(mswHandlers.length).toBeGreaterThan(0);
    const stale = mswHandlers
      .filter((handler) => !registered.has(handler.command))
      .map(
        (handler) =>
          `${loc(handler)} mocks "${handler.command}", which is not registered`,
      );
    expect(stale).toEqual([]);
  });
});
