import fs from "node:fs";
import path from "node:path";
import ts from "typescript";
import { describe, expect, it } from "vitest";

/**
 * Guards the frontend <-> backend IPC contract by parsing source text:
 * - every `invoke("<name>")` in `src` targets a command registered in
 *   `tauri::generate_handler!` (`src-tauri/src/lib.rs`);
 * - every key of a literal `invoke` payload object is a parameter of that
 *   command, and every required (non-`Option`) parameter is passed;
 * - every MSW `http://tauri.local/<name>` handler mocks a registered command;
 * - every registered command is reachable from a live `invoke()` call: one
 *   outside `src/lib/api`, or one inside an API wrapper something uses.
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

/**
 * Registered commands that may have no live `invoke()` call (see
 * `resolveInvokeLiveness`), each with the reason. Remove an entry once the
 * command is wired to the UI or deleted; the contract test fails on stale ones.
 */
export const ALLOW_UNINVOKED: Record<string, string> = {
  enter_lightweight_mode:
    "lightweight mode is tray-driven in Rust; no UI invoke",
  exit_lightweight_mode:
    "lightweight mode is tray-driven in Rust; no UI invoke",
  is_lightweight_mode: "lightweight mode is tray-driven in Rust; no UI invoke",
  get_copilot_optimizer_config: "backend setting without UI",
  set_copilot_optimizer_config: "backend setting without UI",
  stream_check_all_providers:
    "deferred: FTR2-11 wires streamCheckAllProviders into a 'Check all' button",
  get_proxy_config:
    "deferred: only reachable via unused wrapper proxyApi.getProxyConfig; SVP2-10 removes the proxy-config chain",
  update_proxy_config:
    "deferred: only reachable via unused wrapper proxyApi.updateProxyConfig; SVP2-10 removes the proxy-config chain",
  sync_session_usage:
    "deferred: only reachable via unused wrapper usageApi.syncSessionUsage; DB2-13 wires it",
  get_usage_data_sources:
    "deferred: only reachable via unused wrapper usageApi.getDataSourceBreakdown; DB2-13 wires it",
  get_claude_code_config_path:
    "only reachable via unused wrapper settingsApi.getClaudeCodeConfigPath; delete or wire up",
  open_config_folder:
    "only reachable via unused wrapper settingsApi.openConfigFolder; delete or wire up",
  get_app_config_path:
    "only reachable via unused wrapper settingsApi.getAppConfigPath; delete or wire up",
  get_auto_launch_status:
    "only reachable via unused wrapper settingsApi.getAutoLaunchStatus; delete or wire up",
  parse_deeplink:
    "only reachable via unused wrapper deeplinkApi.parseDeeplink; delete or wire up",
  is_live_takeover_active:
    "only reachable via unused wrapper proxyApi.isLiveTakeoverActive; delete or wire up",
  switch_proxy_provider:
    "only reachable via unused wrapper proxyApi.switchProxyProvider; delete or wire up",
  get_circuit_breaker_config:
    "only reachable via unused wrapper failoverApi.getCircuitBreakerConfig; delete or wire up",
  update_circuit_breaker_config:
    "only reachable via unused wrapper failoverApi.updateCircuitBreakerConfig; delete or wire up",
  get_usage_summary:
    "only reachable via unused wrapper usageApi.getUsageSummary; delete or wire up",
  is_proxy_running:
    "only reachable via unused wrapper proxyApi.isProxyRunning; delete or wire up",
  get_universal_provider:
    "only reachable via unused wrapper universalProvidersApi.get; delete or wire up",
};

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

/** API wrapper modules; an `invoke()` in them is live only if its wrapper is used. */
const API_DIR = "src/lib/api/";
/** Barrel re-exporting the API modules; a re-export there is not a use. */
const API_BARREL = "src/lib/api/index.ts";

interface SourceText {
  /** Repo-relative POSIX path. */
  file: string;
  text: string;
}

interface ResolvedInvoke extends Location {
  command: string;
  /** Nearest enclosing named function; null for a module-level call. */
  wrapper: string | null;
  /**
   * Module-level object the wrapper is a member of (`fooApi` for
   * `export const fooApi = { bar() {...} }`); null for other wrappers.
   */
  owner: string | null;
  live: boolean;
}

const toPosix = (file: string) => file.split(path.sep).join("/");

function parseTs({ file, text }: SourceText): ts.SourceFile {
  const kind = file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  return ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, kind);
}

function declaredName(
  name: ts.PropertyName | ts.BindingName | undefined,
): string | null {
  if (!name) return null;
  if (
    ts.isIdentifier(name) ||
    ts.isPrivateIdentifier(name) ||
    ts.isStringLiteralLike(name) ||
    ts.isNumericLiteral(name)
  ) {
    return name.text;
  }
  return null;
}

/**
 * Name of the module-level variable whose object literal `member` belongs to
 * (`export const fooApi = { bar() {...} }` -> `fooApi`); null otherwise.
 */
function objectOwnerOf(member: ts.Node): string | null {
  if (!ts.isObjectLiteralExpression(member.parent)) return null;
  let cur: ts.Node = member.parent.parent;
  while (
    ts.isParenthesizedExpression(cur) ||
    ts.isAsExpression(cur) ||
    ts.isSatisfiesExpression(cur)
  ) {
    cur = cur.parent;
  }
  return ts.isVariableDeclaration(cur) &&
    ts.isIdentifier(cur.name) &&
    ts.isVariableDeclarationList(cur.parent) &&
    ts.isVariableStatement(cur.parent.parent) &&
    ts.isSourceFile(cur.parent.parent.parent)
    ? cur.name.text
    : null;
}

type Wrapper = Pick<ResolvedInvoke, "wrapper" | "owner">;

/**
 * Function wrapping `node`: the nearest function or method declaration, or
 * the variable / object property an enclosing arrow function or function
 * expression is assigned to, plus the object it is a member of. Variables and
 * properties between the call and its first enclosing function
 * (`const x = await invoke(...)`) are locals of the call site, not wrappers.
 */
function wrapperOf(node: ts.Node): Wrapper {
  let insideFunction = false;
  for (let cur = node.parent; cur && !ts.isSourceFile(cur); cur = cur.parent) {
    if (ts.isFunctionDeclaration(cur) || ts.isMethodDeclaration(cur)) {
      const name = declaredName(cur.name);
      if (name !== null) return { wrapper: name, owner: objectOwnerOf(cur) };
      insideFunction = true;
    } else if (ts.isArrowFunction(cur) || ts.isFunctionExpression(cur)) {
      insideFunction = true;
    } else if (insideFunction && ts.isVariableDeclaration(cur)) {
      return { wrapper: declaredName(cur.name), owner: null };
    } else if (insideFunction && ts.isPropertyAssignment(cur)) {
      return { wrapper: declaredName(cur.name), owner: objectOwnerOf(cur) };
    }
  }
  return { wrapper: null, owner: null };
}

type WrappedInvoke = Omit<ResolvedInvoke, "file" | "live">;

/** `invoke("literal")` / `invoke<T>("literal")` calls with their wrappers. */
function collectInvokes(sourceFile: ts.SourceFile): WrappedInvoke[] {
  const found: WrappedInvoke[] = [];
  const visit = (node: ts.Node): void => {
    if (
      ts.isCallExpression(node) &&
      ts.isIdentifier(node.expression) &&
      node.expression.text === "invoke" &&
      node.arguments.length > 0 &&
      ts.isStringLiteralLike(node.arguments[0])
    ) {
      found.push({
        command: node.arguments[0].text,
        line:
          sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile))
            .line + 1,
        ...wrapperOf(node),
      });
    }
    ts.forEachChild(node, visit);
  };
  visit(sourceFile);
  return found;
}

/** How often each identifier occurs as an AST node (comments and strings excluded). */
function identifierCounts(sourceFile: ts.SourceFile): Map<string, number> {
  const counts = new Map<string, number>();
  const visit = (node: ts.Node): void => {
    if (ts.isIdentifier(node)) {
      counts.set(node.text, (counts.get(node.text) ?? 0) + 1);
    }
    ts.forEachChild(node, visit);
  };
  visit(sourceFile);
  return counts;
}

/** How a file uses the objects that member wrappers belong to. */
interface OwnerUses {
  /**
   * `owner.member` pairs read as `owner.member`, `ns.owner.member`,
   * `owner["member"]` or `const { member } = owner`.
   */
  members: Set<string>;
  /**
   * Owners used as a bare value (passed, spread, returned, aliased): all of
   * their members count as used.
   */
  whole: Set<string>;
}

/**
 * Collects the uses of `owners` in `sourceFile`. Member accesses are matched
 * by the owner's name wherever they occur. A bare value use only counts where
 * the name is bound to the owner: in its declaring file (`declared`) or
 * through a static import, so a same-named local such as a prop or state
 * variable is not taken for the API object. Type positions (`typeof owner`)
 * invoke nothing and are ignored.
 */
function ownerUses(
  sourceFile: ts.SourceFile,
  owners: ReadonlySet<string>,
  declared: ReadonlySet<string>,
): OwnerUses {
  const uses: OwnerUses = { members: new Set(), whole: new Set() };
  const bound = new Map([...declared].map((owner) => [owner, owner]));
  for (const statement of sourceFile.statements) {
    const named = ts.isImportDeclaration(statement)
      ? statement.importClause?.namedBindings
      : undefined;
    if (!named || !ts.isNamedImports(named)) continue;
    for (const element of named.elements) {
      const imported = (element.propertyName ?? element.name).text;
      if (owners.has(imported)) bound.set(element.name.text, imported);
    }
  }

  const ownerOf = (expr: ts.Expression): string | null => {
    if (ts.isIdentifier(expr)) {
      return bound.get(expr.text) ?? (owners.has(expr.text) ? expr.text : null);
    }
    if (ts.isPropertyAccessExpression(expr) && owners.has(expr.name.text)) {
      return expr.name.text;
    }
    return null;
  };
  const isBareValue = (id: ts.Identifier): boolean => {
    const parent = id.parent;
    if (
      (ts.isPropertyAccessExpression(parent) ||
        ts.isElementAccessExpression(parent)) &&
      parent.expression === id
    ) {
      return false;
    }
    if (
      ts.isVariableDeclaration(parent) &&
      parent.initializer === id &&
      ts.isObjectBindingPattern(parent.name)
    ) {
      return false;
    }
    if (ts.isShorthandPropertyAssignment(parent)) return true;
    if (ts.isTypeQueryNode(parent) || ts.isQualifiedName(parent)) return false;
    // Declared names, property keys and import / export specifiers.
    const named = parent as { name?: ts.Node; propertyName?: ts.Node };
    return named.name !== id && named.propertyName !== id;
  };

  const visit = (node: ts.Node): void => {
    if (ts.isPropertyAccessExpression(node)) {
      const owner = ownerOf(node.expression);
      if (owner) uses.members.add(`${owner}.${node.name.text}`);
    } else if (ts.isElementAccessExpression(node)) {
      const owner = ownerOf(node.expression);
      const key = node.argumentExpression;
      if (owner && ts.isStringLiteralLike(key)) {
        uses.members.add(`${owner}.${key.text}`);
      } else if (owner) {
        uses.whole.add(owner);
      }
    } else if (
      ts.isVariableDeclaration(node) &&
      ts.isObjectBindingPattern(node.name) &&
      node.initializer
    ) {
      const owner = ownerOf(node.initializer);
      if (owner) {
        for (const element of node.name.elements) {
          const key = element.dotDotDotToken
            ? null
            : declaredName(element.propertyName ?? element.name);
          if (key === null) uses.whole.add(owner);
          else uses.members.add(`${owner}.${key}`);
        }
      }
    } else if (
      ts.isIdentifier(node) &&
      bound.has(node.text) &&
      isBareValue(node)
    ) {
      uses.whole.add(bound.get(node.text)!);
    }
    ts.forEachChild(node, visit);
  };
  visit(sourceFile);
  return uses;
}

/**
 * Classifies every literal `invoke()` call of the given non-test src files.
 * A call is live when it sits outside `src/lib/api/`, runs at module level,
 * or its wrapper is used outside the API barrel:
 * - a member of a module-level object (`fooApi = { bar() {...} }`) only
 *   through that object: `fooApi.bar`, `fooApi["bar"]`, `const { bar } =
 *   fooApi`, or `fooApi` itself passed around as a value (see `ownerUses`);
 *   a prop, local or `Map.get` that merely shares the member's name is not
 *   a use;
 * - any other wrapper when its name occurs as an identifier in another src
 *   file or at least twice in its own file (declaration + use). Generic names
 *   of such top-level wrappers that also occur elsewhere count as used (known
 *   false negative).
 */
function resolveInvokeLiveness(
  sources: readonly SourceText[],
): ResolvedInvoke[] {
  const parsed = sources.map((source) => {
    const sourceFile = parseTs(source);
    return {
      file: source.file,
      sourceFile,
      invokes: collectInvokes(sourceFile),
      identifiers: identifierCounts(sourceFile),
    };
  });
  const ownersIn = (invokes: readonly WrappedInvoke[]) =>
    new Set(invokes.flatMap(({ owner }) => (owner === null ? [] : [owner])));
  const owners = ownersIn(parsed.flatMap(({ invokes }) => invokes));
  const ownerUsesByFile = parsed
    .filter(({ file }) => file !== API_BARREL)
    .map(({ sourceFile, invokes }) =>
      ownerUses(sourceFile, owners, ownersIn(invokes)),
    );
  const usedIn = (name: string, ownFile: string) =>
    parsed.some(
      (other) =>
        other.file !== ownFile &&
        other.file !== API_BARREL &&
        other.identifiers.has(name),
    );
  const memberUsed = (owner: string, member: string) =>
    ownerUsesByFile.some(
      (uses) => uses.whole.has(owner) || uses.members.has(`${owner}.${member}`),
    );

  return parsed.flatMap(({ file, invokes, identifiers }) =>
    invokes.map(({ command, line, wrapper, owner }) => ({
      file,
      line,
      command,
      wrapper,
      owner,
      live:
        !file.startsWith(API_DIR) ||
        wrapper === null ||
        (owner === null
          ? (identifiers.get(wrapper) ?? 0) >= 2 || usedIn(wrapper, file)
          : memberUsed(owner, wrapper)),
    })),
  );
}

const readSrcSources = (): SourceText[] =>
  listFiles(SRC_DIR, [".ts", ".tsx"])
    .filter((file) => !/\.(test|spec)\.tsx?$/.test(file))
    .map((file) => ({
      file: toPosix(rel(file)),
      text: fs.readFileSync(file, "utf8"),
    }));

const registered = parseRegisteredCommands();
const { signatures, unparseable } = parseRustCommands();
const { calls, dynamic, unreadable: unreadablePayloads } = parseInvokeCalls();
const mswHandlers = parseMswHandlers();
const resolvedInvokes = resolveInvokeLiveness(readSrcSources());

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

  it("every registered command is reachable from a used invoke() call", () => {
    const allowed = new Set(Object.keys(ALLOW_UNINVOKED));
    const problems: string[] = [];
    for (const [command, where] of registered) {
      if (allowed.has(command)) continue;
      const invokes = resolvedInvokes.filter(
        (call) => call.command === command,
      );
      if (invokes.some((call) => call.live)) continue;
      if (invokes.length === 0) {
        problems.push(
          `${command} (${loc(where)}) is registered but never invoked from src: delete it, or add it to ALLOW_UNINVOKED with a reason`,
        );
        continue;
      }
      const wrappers = invokes
        .map(
          (call) =>
            `${call.owner ? `${call.owner}.` : ""}${call.wrapper} (${loc(call)})`,
        )
        .join(", ");
      problems.push(
        `${command} (${loc(where)}) is only invoked by unused wrapper(s) ${wrappers}: use or delete them and the command, or add it to ALLOW_UNINVOKED with a reason`,
      );
    }
    expect(problems).toEqual([]);
  });

  it("keeps ALLOW_UNINVOKED free of stale entries", () => {
    const stale = Object.entries(ALLOW_UNINVOKED).flatMap(
      ([command, reason]) => {
        if (!reason.trim())
          return [`ALLOW_UNINVOKED.${command} needs a reason`];
        if (!registered.has(command)) {
          return [
            `ALLOW_UNINVOKED.${command} is no longer registered: remove the entry`,
          ];
        }
        const live = resolvedInvokes.find(
          (call) => call.command === command && call.live,
        );
        return live
          ? [
              `ALLOW_UNINVOKED.${command} now has a live invoke() at ${loc(live)}: remove the entry`,
            ]
          : [];
      },
    );
    expect(stale).toEqual([]);
  });
});

describe("invoke() wrapper resolution", () => {
  const liveness = (sources: SourceText[]) =>
    Object.fromEntries(
      resolveInvokeLiveness(sources).map((call) => [
        call.command,
        { wrapper: call.wrapper, live: call.live },
      ]),
    );

  it("treats a top-level wrapper as live only when another file uses it", () => {
    const api = {
      file: "src/lib/api/foo.ts",
      text: [
        'export async function foo() { return invoke("a"); }',
        'export async function unused() { return invoke<string>("b"); }',
      ].join("\n"),
    };
    const component = {
      file: "src/components/Foo.tsx",
      text: [
        'import { foo } from "@/lib/api/foo";',
        "// unused() is only mentioned in a comment",
        'const label = "unused";',
        "export const Foo = () => <button onClick={() => foo()}>{label}</button>;",
      ].join("\n"),
    };
    expect(liveness([api, component])).toEqual({
      a: { wrapper: "foo", live: true },
      b: { wrapper: "unused", live: false },
    });
  });

  it("resolves object members referenced as fooApi.bar", () => {
    const api = {
      file: "src/lib/api/foo.ts",
      text: [
        "export const fooApi = {",
        '  async bar() { return invoke("b"); },',
        '  baz: async () => invoke("c"),',
        '  async qux() { const result = await invoke<number>("d"); return result; },',
        "};",
      ].join("\n"),
    };
    const hook = {
      file: "src/hooks/useFoo.ts",
      text: "export const useFoo = () => [fooApi.bar(), fooApi.qux()];",
    };
    expect(liveness([api, hook])).toEqual({
      b: { wrapper: "bar", live: true },
      c: { wrapper: "baz", live: false },
      d: { wrapper: "qux", live: true },
    });
  });

  it("counts a namespace-import member use but not a barrel re-export", () => {
    const api = {
      file: "src/lib/api/config.ts",
      text: [
        'export async function x() { return invoke("c"); }',
        'export async function y() { return invoke("d"); }',
      ].join("\n"),
    };
    const barrel = {
      file: API_BARREL,
      text: 'export * as configApi from "./config";\nexport { y } from "./config";',
    };
    const component = {
      file: "src/components/Config.tsx",
      text: 'import { configApi } from "@/lib/api";\nvoid configApi.x();',
    };
    expect(liveness([api, barrel, component])).toEqual({
      c: { wrapper: "x", live: true },
      d: { wrapper: "y", live: false },
    });
  });

  it("does not count a prop, local or Map.get sharing an object member's name", () => {
    const api = {
      file: "src/lib/api/proxy.ts",
      text: [
        "export const proxyApi = {",
        '  async isProxyRunning() { return invoke("p"); },',
        '  async get(id: string) { return invoke("g", { id }); },',
        "};",
      ].join("\n"),
    };
    const app = {
      file: "src/App.tsx",
      text: [
        "const isProxyRunning = true;",
        'new Map().get("x");',
        "export const A = () => <L isProxyRunning={isProxyRunning} />;",
      ].join("\n"),
    };
    expect(liveness([api, app])).toEqual({
      p: { wrapper: "isProxyRunning", live: false },
      g: { wrapper: "get", live: false },
    });

    const hook = {
      file: "src/hooks/useProxy.ts",
      text: "export const useProxy = () => proxyApi.isProxyRunning();",
    };
    expect(liveness([api, app, hook])).toEqual({
      p: { wrapper: "isProxyRunning", live: true },
      g: { wrapper: "get", live: false },
    });
  });

  it("counts element access, destructuring and an imported object passed as a value", () => {
    const api = {
      file: "src/lib/api/foo.ts",
      text: [
        "export const fooApi = {",
        '  async a() { return invoke("a"); },',
        '  async b() { return invoke("b"); },',
        '  async c() { return invoke("c"); },',
        "};",
        'export const barApi = { async d() { return invoke("d"); } };',
        'export const bazApi = { async e() { return invoke("e"); } };',
        'export const quxApi = { async f() { return invoke("f"); } };',
      ].join("\n"),
    };
    const hook = {
      file: "src/hooks/useFoo.ts",
      text: [
        'import { barApi as api, quxApi } from "@/lib/api";',
        'void fooApi["a"]();',
        "const { b: renamed } = fooApi;",
        "register(api, renamed);",
        "type Qux = typeof quxApi;",
        "export const useBaz = () => {",
        "  const [bazApi] = useState<Qux | null>(null);",
        "  return { bazApi };",
        "};",
      ].join("\n"),
    };
    expect(liveness([api, hook])).toEqual({
      a: { wrapper: "a", live: true },
      b: { wrapper: "b", live: true },
      c: { wrapper: "c", live: false },
      d: { wrapper: "d", live: true },
      e: { wrapper: "e", live: false },
      f: { wrapper: "f", live: false },
    });
  });

  it("counts a wrapper used in its own file and calls outside src/lib/api", () => {
    const api = {
      file: "src/lib/api/inner.ts",
      text: [
        'async function inner() { return invoke("e"); }',
        "export async function outer() { return inner(); }",
      ].join("\n"),
    };
    const app = {
      file: "src/App.tsx",
      text: 'function boot() { void invoke("f"); }',
    };
    expect(liveness([api, app])).toEqual({
      e: { wrapper: "inner", live: true },
      f: { wrapper: "boot", live: true },
    });
  });
});
