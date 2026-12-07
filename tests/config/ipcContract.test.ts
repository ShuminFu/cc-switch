// @vitest-environment node
import fs from "node:fs";
import path from "node:path";
import ts from "typescript";
import { describe, expect, it } from "vitest";
import { REPO_ROOT, listSourceFiles } from "./sourceFiles";

/**
 * IPC contract between the frontend and the Rust backend.
 *
 * Frontend tests route `invoke()` to MSW handlers that accept any payload, and
 * Rust tests call services directly, so a renamed command or parameter compiles,
 * passes both suites and only fails at runtime ("command X missing required key
 * Y"), or silently becomes `None` for an `Option` parameter. This test scans both
 * sides statically:
 *
 * - Rust: the `tauri::generate_handler![…]` list in `src-tauri/src/lib.rs` and
 *   every `#[tauri::command]` signature under `src-tauri/src`. Tauri derives the
 *   payload key of each parameter from its name (`r#` removed, then
 *   lowerCamelCase unless `rename_all = "snake_case"`); injected parameters
 *   (`State`, `AppHandle`, windows, `tauri::ipc::Request`, scopes) are not keys.
 * - Frontend: every `invoke("<command>", <payload>?)` in non-test `src/**` files,
 *   parsed with the TypeScript compiler API.
 * - Tests: every literal MSW Tauri route (`${TAURI_ENDPOINT}/<command>` or
 *   `"http://tauri.local/<command>"`) under `tests/**`.
 *
 * New commands are picked up automatically. A command the frontend never
 * invokes must be listed in `BACKEND_ONLY_OR_UNUSED` below.
 */

const THIS_FILE = "tests/config/ipcContract.test.ts";
const RUST_SRC_DIR = path.join(REPO_ROOT, "src-tauri", "src");
const HANDLER_FILE = path.join(RUST_SRC_DIR, "lib.rs");
const TESTS_DIR = path.join(REPO_ROOT, "tests");

/**
 * Registered commands that no file under `src/` invokes. Every entry must still
 * be registered in `generate_handler!` and still be uninvoked, so the list
 * cannot rot.
 *
 * When you add a command that only the backend, the tray or an external caller
 * uses, add it here with a comment saying why. When the frontend starts
 * invoking an entry, remove it.
 */
const BACKEND_ONLY_OR_UNUSED: readonly string[] = [
  // Lightweight mode is entered and left from the tray / window lifecycle;
  // the commands stay registered for manual testing.
  "enter_lightweight_mode",
  "exit_lightweight_mode",
  "is_lightweight_mode",
  // Legacy config-status probes with no current UI caller.
  "get_claude_config_status",
  "get_config_status",
  // Copilot optimizer settings have no UI yet.
  "get_copilot_optimizer_config",
  "set_copilot_optimizer_config",
  // Hermes live-config helper with no current UI caller.
  "get_hermes_live_provider",
  // Legacy deep-link import, kept for compatibility (the UI uses
  // import_from_deeplink_unified).
  "import_from_deeplink",
  // Claude plugin probes; the settings flow only calls
  // apply_claude_plugin_config.
  "is_claude_plugin_applied",
  "read_claude_plugin_config",
  "get_claude_plugin_status",
];

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

function toPosix(relative: string): string {
  return relative.split(path.sep).join("/");
}

function repoRelative(file: string): string {
  return toPosix(path.relative(REPO_ROOT, file));
}

function lineAt(text: string, index: number): number {
  let line = 1;
  for (let i = 0; i < index && i < text.length; i++) {
    if (text.charCodeAt(i) === 10) line++;
  }
  return line;
}

function listFiles(dir: string, extensions: readonly string[]): string[] {
  const files: string[] = [];
  const walk = (current: string) => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const fullPath = path.join(current, entry.name);
      if (entry.isDirectory()) {
        walk(fullPath);
      } else if (
        entry.isFile() &&
        extensions.includes(path.extname(entry.name))
      ) {
        files.push(fullPath);
      }
    }
  };
  walk(dir);
  return files.sort();
}

// ---------------------------------------------------------------------------
// Case conversion (port of heck 0.5, which tauri-macros uses for keys)
// ---------------------------------------------------------------------------

const isLower = (c: string) => c !== c.toUpperCase() && c === c.toLowerCase();
const isUpper = (c: string) => c !== c.toLowerCase() && c === c.toUpperCase();

/** Case of the last cased character since the previous word boundary. */
type WordMode = "boundary" | "lower" | "upper";

/** Splits an identifier into words exactly like heck's `transform`. */
function heckWords(input: string): string[] {
  const words: string[] = [];
  for (const word of input.split(/[^\p{L}\p{N}]/u)) {
    const chars = [...word];
    let init = 0;
    let mode: WordMode = "boundary";
    for (let i = 0; i < chars.length; i++) {
      const c = chars[i];
      if (i + 1 >= chars.length) {
        words.push(chars.slice(init).join(""));
        break;
      }
      const next = chars[i + 1];
      const nextMode: WordMode = isLower(c)
        ? "lower"
        : isUpper(c)
          ? "upper"
          : mode;
      if (nextMode === "lower" && isUpper(next)) {
        words.push(chars.slice(init, i + 1).join(""));
        init = i + 1;
        mode = "boundary";
      } else if (mode === "upper" && isUpper(c) && isLower(next)) {
        words.push(chars.slice(init, i).join(""));
        init = i;
        mode = "boundary";
      } else {
        mode = nextMode;
      }
    }
  }
  return words;
}

function toLowerCamelCase(input: string): string {
  return heckWords(input)
    .map((word, index) =>
      index === 0
        ? word.toLowerCase()
        : word.charAt(0).toUpperCase() + word.slice(1).toLowerCase(),
    )
    .join("");
}

function toSnakeCase(input: string): string {
  return heckWords(input)
    .map((word) => word.toLowerCase())
    .join("_");
}

// ---------------------------------------------------------------------------
// Rust side
// ---------------------------------------------------------------------------

interface RustParam {
  name: string;
  key: string;
  optional: boolean;
}

interface RustCommand {
  name: string;
  file: string;
  line: number;
  /** Payload parameters only (injected parameters are dropped). */
  params: RustParam[];
}

interface RustParseFailure {
  file: string;
  line: number;
  reason: string;
}

/**
 * Parameter types Tauri injects instead of reading them from the payload,
 * matched on the type's last path segment. `Request` is injected only as
 * `tauri::ipc::Request` / `ipc::Request` (a bare `Request` is a payload type,
 * e.g. `DeepLinkImportRequest`); `Channel` is read from a payload key.
 */
const INJECTED_TYPES = new Set([
  "State",
  "AppHandle",
  "Window",
  "WebviewWindow",
  "Webview",
  "CommandScope",
  "GlobalScope",
]);

/**
 * Blanks out `//` and `/* *\/` comments with spaces (newlines kept), so offsets
 * and line numbers in the result match the input. String literals are kept.
 */
function stripRustComments(text: string): string {
  const blank = (chunk: string) => chunk.replace(/[^\n]/g, " ");
  let out = "";
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    const next = text[i + 1];
    if (c === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') {
        j += text[j] === "\\" ? 2 : 1;
      }
      out += text.slice(i, j + 1);
      i = j + 1;
    } else if (c === "/" && next === "/") {
      let j = i;
      while (j < text.length && text[j] !== "\n") j++;
      out += blank(text.slice(i, j));
      i = j;
    } else if (c === "/" && next === "*") {
      let depth = 1;
      let j = i + 2;
      while (j < text.length && depth > 0) {
        if (text[j] === "/" && text[j + 1] === "*") {
          depth++;
          j += 2;
        } else if (text[j] === "*" && text[j + 1] === "/") {
          depth--;
          j += 2;
        } else {
          j++;
        }
      }
      out += blank(text.slice(i, j));
      i = j;
    } else {
      out += c;
      i++;
    }
  }
  return out;
}

/**
 * Index just past the bracket that closes the one at `start`, treating
 * `()`, `[]`, `{}` and `<>` as nesting (`->` / `=>` are not brackets).
 */
function skipBalanced(text: string, start: number): number {
  const opens = "([{<";
  const closes = ")]}>";
  let depth = 0;
  for (let i = start; i < text.length; i++) {
    const c = text[i];
    if (c === '"') {
      i++;
      while (i < text.length && text[i] !== '"') {
        if (text[i] === "\\") i++;
        i++;
      }
      continue;
    }
    if (c === ">" && (text[i - 1] === "-" || text[i - 1] === "=")) continue;
    if (opens.includes(c)) depth++;
    else if (closes.includes(c)) {
      depth--;
      if (depth === 0) return i + 1;
    }
  }
  return -1;
}

/**
 * Splits on commas that are not nested in any bracket; each part keeps the
 * offset of its first character in `text`.
 */
function splitTopLevelWithOffsets(
  text: string,
): Array<{ text: string; start: number }> {
  const parts: Array<{ text: string; start: number }> = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === ">" && (text[i - 1] === "-" || text[i - 1] === "=")) continue;
    if ("([{<".includes(c)) depth++;
    else if (")]}>".includes(c)) depth--;
    else if (c === "," && depth === 0) {
      parts.push({ text: text.slice(start, i), start });
      start = i + 1;
    }
  }
  parts.push({ text: text.slice(start), start });
  return parts;
}

function splitTopLevel(text: string): string[] {
  return splitTopLevelWithOffsets(text)
    .map((part) => part.text.trim())
    .filter(Boolean);
}

/** Drops leading `#[…]` attributes. */
function stripLeadingAttributes(text: string): string {
  let rest = text.trimStart();
  while (rest.startsWith("#[") || rest.startsWith("#![")) {
    const end = skipBalanced(rest, rest.indexOf("["));
    if (end < 0) return rest;
    rest = rest.slice(end).trimStart();
  }
  return rest;
}

function typePath(type: string): string {
  const withoutRef = type
    .trim()
    .replace(/^&\s*(?:'\w+\s+)?(?:mut\s+)?/, "")
    .replace(/^(?:dyn|impl)\s+/, "");
  const genericStart = withoutRef.indexOf("<");
  const bare =
    genericStart >= 0 ? withoutRef.slice(0, genericStart) : withoutRef;
  return bare.replace(/\s+/g, "");
}

function isInjectedType(type: string): boolean {
  const fullPath = typePath(type);
  const last = fullPath.split("::").pop() ?? "";
  if (last === "Request") return /(^|::)ipc::Request$/.test(fullPath);
  return INJECTED_TYPES.has(last);
}

function isOptionType(type: string): boolean {
  return (typePath(type).split("::").pop() ?? "") === "Option";
}

const FN_HEADER =
  /^(?:pub(?:\s*\([^)]*\))?\s+)?(?:(?:async|const|unsafe)\s+)*fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*/;
const PARAM_PATTERN =
  /^(?:mut\s+)?(?:r#)?([A-Za-z_][A-Za-z0-9_]*)\s*:\s*([\s\S]+)$/;

/**
 * Parses every `#[tauri::command…]` function in a Rust file. The attribute must
 * start a line (so mentions in doc comments are ignored); comments are stripped
 * only within the span from the attribute to the function body's `{`.
 */
function parseRustCommands(
  source: string,
  file: string,
): { commands: RustCommand[]; failures: RustParseFailure[] } {
  const commands: RustCommand[] = [];
  const failures: RustParseFailure[] = [];
  const attributePattern = /^[ \t]*(#\[tauri::command\b)/gm;

  for (const match of source.matchAll(attributePattern)) {
    const start = (match.index ?? 0) + match[0].indexOf("#");
    const line = lineAt(source, start);
    const fail = (reason: string) => failures.push({ file, line, reason });

    // The span ends at the first `{` outside comments, strings and brackets.
    let end = -1;
    let depth = 0;
    for (let i = start; i < source.length; i++) {
      const c = source[i];
      if (c === "/" && source[i + 1] === "/") {
        while (i < source.length && source[i] !== "\n") i++;
      } else if (c === "/" && source[i + 1] === "*") {
        const close = source.indexOf("*/", i + 2);
        if (close < 0) break;
        i = close + 1;
      } else if (c === '"') {
        i++;
        while (i < source.length && source[i] !== '"') {
          if (source[i] === "\\") i++;
          i++;
        }
      } else if (c === "(" || c === "[") {
        depth++;
      } else if (c === ")" || c === "]") {
        depth--;
      } else if (c === "{" && depth === 0) {
        end = i;
        break;
      }
    }
    if (end < 0) {
      fail("no function body found after #[tauri::command]");
      continue;
    }

    const span = stripRustComments(source.slice(start, end));
    const attrEnd = skipBalanced(span, span.indexOf("["));
    if (attrEnd < 0) {
      fail("unterminated #[tauri::command] attribute");
      continue;
    }
    const attribute = span.slice(0, attrEnd);
    const snakeCase = /rename_all\s*=\s*"snake_case"/.test(attribute);

    const header = stripLeadingAttributes(span.slice(attrEnd));
    const fnMatch = FN_HEADER.exec(header);
    if (!fnMatch) {
      fail("could not find `fn <name>` after #[tauri::command]");
      continue;
    }
    const name = fnMatch[1];
    let rest = header.slice(fnMatch[0].length);
    if (rest.startsWith("<")) {
      const genericsEnd = skipBalanced(rest, 0);
      if (genericsEnd < 0) {
        fail(`could not parse the generics of command "${name}"`);
        continue;
      }
      rest = rest.slice(genericsEnd).trimStart();
    }
    if (!rest.startsWith("(")) {
      fail(`could not find the parameter list of command "${name}"`);
      continue;
    }
    const paramsEnd = skipBalanced(rest, 0);
    if (paramsEnd < 0) {
      fail(`unterminated parameter list of command "${name}"`);
      continue;
    }

    const params: RustParam[] = [];
    let ok = true;
    for (const rawParam of splitTopLevel(rest.slice(1, paramsEnd - 1))) {
      const param = stripLeadingAttributes(rawParam);
      const paramMatch = PARAM_PATTERN.exec(param);
      if (!paramMatch) {
        fail(`could not parse parameter \`${param}\` of command "${name}"`);
        ok = false;
        break;
      }
      const [, paramName, type] = paramMatch;
      if (isInjectedType(type)) continue;
      params.push({
        name: paramName,
        key: snakeCase ? toSnakeCase(paramName) : toLowerCamelCase(paramName),
        optional: isOptionType(type),
      });
    }
    if (ok) commands.push({ name, file, line, params });
  }

  return { commands, failures };
}

interface HandlerEntry {
  name: string;
  path: string;
  line: number;
}

/** Entries of `tauri::generate_handler![…]` (last path segment = command). */
function parseGenerateHandler(source: string): HandlerEntry[] {
  const marker = source.indexOf("generate_handler![");
  if (marker < 0) return [];
  const open = source.indexOf("[", marker);
  const close = skipBalanced(source, open);
  if (close < 0) return [];
  // Comments are blanked in place, so offsets still map to `source`.
  const body = stripRustComments(source.slice(open + 1, close - 1));
  const entries: HandlerEntry[] = [];
  for (const part of splitTopLevelWithOffsets(body)) {
    const entryPath = stripLeadingAttributes(part.text).trim();
    if (!entryPath) continue;
    const offset = open + 1 + part.start + part.text.lastIndexOf(entryPath);
    entries.push({
      name: entryPath.split("::").pop()!.trim(),
      path: entryPath.replace(/\s+/g, ""),
      line: lineAt(source, offset),
    });
  }
  return entries;
}

// ---------------------------------------------------------------------------
// TypeScript side
// ---------------------------------------------------------------------------

type InvokePayload =
  | { kind: "none" }
  /** `open`: a spread, computed key or mutable object may add more keys. */
  | { kind: "object"; keys: string[]; open: boolean }
  /** Not statically resolvable: the command name is checked, keys are not. */
  | { kind: "opaque"; text: string };

interface InvokeCall {
  command: string | null;
  file: string;
  line: number;
  payload: InvokePayload;
}

function propertyNameText(name: ts.PropertyName): string | null {
  if (ts.isIdentifier(name) || ts.isPrivateIdentifier(name)) return name.text;
  if (ts.isStringLiteral(name) || ts.isNumericLiteral(name)) return name.text;
  if (ts.isNoSubstitutionTemplateLiteral(name)) return name.text;
  return null;
}

function objectLiteralPayload(
  node: ts.ObjectLiteralExpression,
): Extract<InvokePayload, { kind: "object" }> {
  const keys: string[] = [];
  let open = false;
  for (const property of node.properties) {
    if (ts.isSpreadAssignment(property)) {
      open = true;
    } else if (ts.isShorthandPropertyAssignment(property)) {
      keys.push(property.name.text);
    } else {
      const key = property.name ? propertyNameText(property.name) : null;
      if (key === null) open = true;
      else keys.push(key);
    }
  }
  return { kind: "object", keys, open };
}

function enclosingScope(node: ts.Node): ts.Node {
  let current: ts.Node | undefined = node.parent;
  while (current) {
    if (ts.isFunctionLike(current) || ts.isSourceFile(current)) return current;
    current = current.parent;
  }
  return node.getSourceFile();
}

/**
 * Resolves `invoke("x", payload)` where `const payload = { … }` is declared in
 * the same function. The object may still be mutated, so it is "open"; keys
 * assigned later as `payload.key = …` are collected as well.
 */
function resolveIdentifierPayload(
  identifier: ts.Identifier,
): InvokePayload | null {
  const scope = enclosingScope(identifier);
  const found: { initializer: ts.ObjectLiteralExpression | null } = {
    initializer: null,
  };
  const assignedKeys: string[] = [];
  const visit = (node: ts.Node) => {
    if (
      ts.isVariableDeclaration(node) &&
      ts.isIdentifier(node.name) &&
      node.name.text === identifier.text &&
      node.initializer &&
      ts.isObjectLiteralExpression(node.initializer) &&
      ts.isVariableDeclarationList(node.parent) &&
      (node.parent.flags & ts.NodeFlags.Const) !== 0
    ) {
      found.initializer = node.initializer;
    }
    if (
      ts.isBinaryExpression(node) &&
      node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
      ts.isPropertyAccessExpression(node.left) &&
      ts.isIdentifier(node.left.expression) &&
      node.left.expression.text === identifier.text
    ) {
      assignedKeys.push(node.left.name.text);
    }
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(scope, visit);
  if (!found.initializer) return null;
  const payload = objectLiteralPayload(found.initializer);
  return {
    kind: "object",
    keys: [...new Set([...payload.keys, ...assignedKeys])],
    open: true,
  };
}

/** Collects every `invoke(…)` call in a TS/TSX source text. */
function collectInvokeCalls(source: string, file: string): InvokeCall[] {
  const sourceFile = ts.createSourceFile(
    file,
    source,
    ts.ScriptTarget.Latest,
    true,
    file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
  );
  const calls: InvokeCall[] = [];
  const visit = (node: ts.Node) => {
    if (
      ts.isCallExpression(node) &&
      ts.isIdentifier(node.expression) &&
      node.expression.text === "invoke"
    ) {
      const [commandArg, payloadArg] = node.arguments;
      const line =
        sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile))
          .line + 1;
      const command =
        commandArg && ts.isStringLiteralLike(commandArg)
          ? commandArg.text
          : null;
      let payload: InvokePayload;
      if (!payloadArg) {
        payload = { kind: "none" };
      } else if (ts.isObjectLiteralExpression(payloadArg)) {
        payload = objectLiteralPayload(payloadArg);
      } else if (ts.isIdentifier(payloadArg)) {
        payload = resolveIdentifierPayload(payloadArg) ?? {
          kind: "opaque",
          text: payloadArg.text,
        };
      } else {
        payload = { kind: "opaque", text: payloadArg.getText(sourceFile) };
      }
      calls.push({ command, file, line, payload });
    }
    ts.forEachChild(node, visit);
  };
  visit(sourceFile);
  return calls;
}

// ---------------------------------------------------------------------------
// Test routes
// ---------------------------------------------------------------------------

interface TestRoute {
  command: string;
  file: string;
  line: number;
}

const TEST_ROUTE_PATTERNS = [
  /`\$\{TAURI_ENDPOINT\}\/([A-Za-z_][A-Za-z0-9_]*)`/g,
  /(["'`])http:\/\/tauri\.local\/([A-Za-z_][A-Za-z0-9_]*)\1/g,
];

/** Literal MSW Tauri routes; parameterized routes (`/:command`) are ignored. */
function collectTestRoutes(source: string, file: string): TestRoute[] {
  const routes: TestRoute[] = [];
  for (const pattern of TEST_ROUTE_PATTERNS) {
    for (const match of source.matchAll(pattern)) {
      const command = match[match.length - 1];
      routes.push({ command, file, line: lineAt(source, match.index ?? 0) });
    }
  }
  return routes.sort((a, b) => a.line - b.line);
}

// ---------------------------------------------------------------------------
// Repository scan
// ---------------------------------------------------------------------------

interface Scan {
  handlers: HandlerEntry[];
  definitions: Map<string, RustCommand[]>;
  failures: RustParseFailure[];
  invokes: InvokeCall[];
  routes: TestRoute[];
}

let cachedScan: Scan | null = null;

function scanRepository(): Scan {
  if (cachedScan) return cachedScan;

  const handlers = parseGenerateHandler(fs.readFileSync(HANDLER_FILE, "utf8"));

  const definitions = new Map<string, RustCommand[]>();
  const failures: RustParseFailure[] = [];
  for (const file of listFiles(RUST_SRC_DIR, [".rs"])) {
    const parsed = parseRustCommands(
      fs.readFileSync(file, "utf8"),
      repoRelative(file),
    );
    failures.push(...parsed.failures);
    for (const command of parsed.commands) {
      const list = definitions.get(command.name) ?? [];
      list.push(command);
      definitions.set(command.name, list);
    }
  }

  const invokes = listSourceFiles().flatMap((file) =>
    collectInvokeCalls(fs.readFileSync(file, "utf8"), repoRelative(file)),
  );

  const routes = listFiles(TESTS_DIR, [".ts", ".tsx"])
    .filter((file) => repoRelative(file) !== THIS_FILE)
    .flatMap((file) =>
      collectTestRoutes(fs.readFileSync(file, "utf8"), repoRelative(file)),
    );

  cachedScan = { handlers, definitions, failures, invokes, routes };
  return cachedScan;
}

const HANDLER_LIST = "generate_handler! in src-tauri/src/lib.rs";
const ALLOWLIST = `BACKEND_ONLY_OR_UNUSED in ${THIS_FILE}`;

function signatureOf(command: RustCommand): string {
  return command.params
    .map((p) => `${p.key}${p.optional ? "?" : ""}`)
    .join(", ");
}

/** The single parsed definition of a registered command (or a problem). */
function resolveDefinition(
  scan: Scan,
  name: string,
): { command?: RustCommand; problem?: string } {
  const defs = scan.definitions.get(name) ?? [];
  if (defs.length === 0) return {};
  const signatures = new Set(defs.map(signatureOf));
  if (signatures.size > 1) {
    return {
      problem: `command "${name}" has ${defs.length} #[tauri::command] definitions with different parameters (${defs
        .map((d) => `${d.file}:${d.line} (${signatureOf(d) || "no keys"})`)
        .join("; ")}); rename one of them`,
    };
  }
  return { command: defs[0] };
}

// ---------------------------------------------------------------------------
// Parser self-tests
// ---------------------------------------------------------------------------

const RUST_FIXTURE = `
/// Sync \`#[tauri::command]\` functions run inline; \`#[tauri::command(async)]\`
/// in a doc comment must not be parsed.
#[tauri::command]
#[allow(deprecated)] // legacy API { with a brace in a comment
pub async fn sample_cmd(
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
    _app: String,
    r#type: String,
    app_type: Option<String>,
    /* inline comment, with a comma */ request: DeepLinkImportRequest,
    items: Vec<crate::session_manager::DeleteSessionRequest>,
    window: tauri::WebviewWindow,
    req: tauri::ipc::Request<'_>,
    bare: Request,
    on_event: Channel<ProgressEvent>, // trailing comment
    mut callback_map: std::collections::HashMap<String, Box<dyn Fn(u8) -> u8>>,
) -> Result<(), String> {
    Ok(())
}

#[tauri::command]
async fn update_tray_menu<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<bool, String> {
    Ok(true)
}

#[tauri::command(rename_all = "snake_case")]
pub fn snake_cmd(app_type: String, max_items: Option<u32>) -> Result<(), String> {
    Ok(())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn queryProviderUsage(provider_id: String, s3_config: Option<String>) -> Result<(), String> {
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn sync_cmd() -> bool { true }
`;

const TS_FIXTURE = `
import { invoke } from "@tauri-apps/api/core";

export async function sample(id: string, extra: Record<string, unknown>) {
  await invoke("no_payload");
  await invoke<string>("with_shorthand", {
    id,
    nested: { inner: 1, deep: { x: 2 } },
    "quoted-key": 1,
  });
  await invoke("with_spread", { id, ...extra });
  const payload = { id, ...extra };
  await invoke("with_identifier", payload);
  const args: Record<string, unknown> = { appType: id };
  args.settingsConfig = "x";
  await invoke("with_mutated_args", args);
  await invoke("with_opaque", buildPayload());
}
`;

describe("IPC contract parsers", () => {
  it("parses Rust command signatures", () => {
    const { commands, failures } = parseRustCommands(
      RUST_FIXTURE,
      "fixture.rs",
    );
    expect(failures).toEqual([]);
    const byName = Object.fromEntries(commands.map((c) => [c.name, c]));
    expect(Object.keys(byName).sort()).toEqual([
      "queryProviderUsage",
      "sample_cmd",
      "snake_cmd",
      "sync_cmd",
      "update_tray_menu",
    ]);

    expect(byName.sample_cmd.line).toBe(4);
    expect(byName.sample_cmd.params).toEqual([
      { name: "_app", key: "app", optional: false },
      { name: "type", key: "type", optional: false },
      { name: "app_type", key: "appType", optional: true },
      { name: "request", key: "request", optional: false },
      { name: "items", key: "items", optional: false },
      { name: "bare", key: "bare", optional: false },
      { name: "on_event", key: "onEvent", optional: false },
      { name: "callback_map", key: "callbackMap", optional: false },
    ]);
    expect(byName.update_tray_menu.params).toEqual([]);
    expect(byName.snake_cmd.params).toEqual([
      { name: "app_type", key: "app_type", optional: false },
      { name: "max_items", key: "max_items", optional: true },
    ]);
    expect(byName.queryProviderUsage.params).toEqual([
      { name: "provider_id", key: "providerId", optional: false },
      { name: "s3_config", key: "s3Config", optional: true },
    ]);
    expect(byName.sync_cmd.params).toEqual([]);
  });

  it("reports signatures it cannot parse instead of skipping them", () => {
    const { commands, failures } = parseRustCommands(
      "#[tauri::command]\npub fn odd((a, b): (u8, u8)) {}\n",
      "odd.rs",
    );
    expect(commands).toEqual([]);
    expect(failures).toHaveLength(1);
    expect(failures[0]).toMatchObject({ file: "odd.rs", line: 1 });
    expect(failures[0].reason).toContain('"odd"');
  });

  it("derives keys like heck", () => {
    expect(toLowerCamelCase("_app")).toBe("app");
    expect(toLowerCamelCase("wsl_shell_by_tool")).toBe("wslShellByTool");
    expect(toLowerCamelCase("s3Config")).toBe("s3Config");
    expect(toLowerCamelCase("providerID")).toBe("providerId");
    expect(toLowerCamelCase("HTTPServer_url")).toBe("httpServerUrl");
    expect(toSnakeCase("_app_type")).toBe("app_type");
  });

  it("parses the generate_handler! list", () => {
    const source = [
      "fn run() {",
      "    builder.invoke_handler(tauri::generate_handler![",
      "        commands::get_settings,",
      "        // a comment, with a comma",
      "        update_tray_menu,",
      "        crate::commands::proxy::start_proxy_server",
      "    ]);",
      "}",
    ].join("\n");
    expect(parseGenerateHandler(source)).toEqual([
      { name: "get_settings", path: "commands::get_settings", line: 3 },
      { name: "update_tray_menu", path: "update_tray_menu", line: 5 },
      {
        name: "start_proxy_server",
        path: "crate::commands::proxy::start_proxy_server",
        line: 6,
      },
    ]);
  });

  it("parses invoke() calls and their payload keys", () => {
    const calls = collectInvokeCalls(TS_FIXTURE, "fixture.ts");
    expect(
      calls.map(({ command, line, payload }) => ({
        command,
        line,
        payload,
      })),
    ).toEqual([
      { command: "no_payload", line: 5, payload: { kind: "none" } },
      {
        command: "with_shorthand",
        line: 6,
        payload: {
          kind: "object",
          keys: ["id", "nested", "quoted-key"],
          open: false,
        },
      },
      {
        command: "with_spread",
        line: 11,
        payload: { kind: "object", keys: ["id"], open: true },
      },
      {
        command: "with_identifier",
        line: 13,
        payload: { kind: "object", keys: ["id"], open: true },
      },
      {
        command: "with_mutated_args",
        line: 16,
        payload: {
          kind: "object",
          keys: ["appType", "settingsConfig"],
          open: true,
        },
      },
      {
        command: "with_opaque",
        line: 17,
        payload: { kind: "opaque", text: "buildPayload()" },
      },
    ]);
  });

  it("finds literal Tauri routes in tests and ignores parameterized ones", () => {
    const source = [
      "http.post(`${TAURI_ENDPOINT}/get_settings`, () => ok),",
      'server.use(http.post("http://tauri.local/nope_cmd", () => ok));',
      "http.post(`${TAURI_ENDPOINT}/:command`, () => ok),",
      "fetch(`${TAURI_ENDPOINT}/${command}`);",
    ].join("\n");
    expect(collectTestRoutes(source, "t.ts")).toEqual([
      { command: "get_settings", file: "t.ts", line: 1 },
      { command: "nope_cmd", file: "t.ts", line: 2 },
    ]);
  });
});

// ---------------------------------------------------------------------------
// Contract
// ---------------------------------------------------------------------------

describe("IPC contract (frontend ↔ Rust commands ↔ MSW handlers)", () => {
  it("scans a non-empty command surface", () => {
    const scan = scanRepository();
    expect(scan.handlers.length).toBeGreaterThan(0);
    expect(scan.invokes.length).toBeGreaterThan(0);
    expect(scan.routes.length).toBeGreaterThan(0);
  });

  it("(a) every invoked command is registered", () => {
    const scan = scanRepository();
    const registered = new Set(scan.handlers.map((h) => h.name));
    const problems: string[] = [];
    for (const call of scan.invokes) {
      if (call.command === null) {
        problems.push(
          `${call.file}:${call.line}: invoke() with a non-literal command name cannot be checked; pass a string literal`,
        );
      } else if (!registered.has(call.command)) {
        problems.push(
          `${call.file}:${call.line}: invoke("${call.command}") targets a command that is not registered in ${HANDLER_LIST}`,
        );
      }
    }
    expect(problems).toEqual([]);
  });

  it("(b) every registered command has a parsed #[tauri::command] definition", () => {
    const scan = scanRepository();
    const problems: string[] = scan.failures.map(
      (f) =>
        `${f.file}:${f.line}: ${f.reason} (extend parseRustCommands in ${THIS_FILE} if the signature is valid)`,
    );
    const seen = new Map<string, HandlerEntry>();
    for (const entry of scan.handlers) {
      const where = `src-tauri/src/lib.rs:${entry.line}`;
      const duplicate = seen.get(entry.name);
      if (duplicate) {
        problems.push(
          `${where}: command "${entry.name}" is registered twice in ${HANDLER_LIST} (also line ${duplicate.line})`,
        );
      }
      seen.set(entry.name, entry);
      const { command, problem } = resolveDefinition(scan, entry.name);
      if (problem) problems.push(`${where}: ${problem}`);
      else if (!command) {
        problems.push(
          `${where}: "${entry.path}" is registered in ${HANDLER_LIST} but no parseable #[tauri::command] fn ${entry.name} was found under src-tauri/src`,
        );
      }
    }
    expect(problems).toEqual([]);
  });

  it("(c) literal invoke() payloads match the Rust parameter keys", () => {
    const scan = scanRepository();
    const problems: string[] = [];
    for (const call of scan.invokes) {
      if (call.command === null) continue;
      const { command } = resolveDefinition(scan, call.command);
      if (!command) continue; // reported by (a) / (b)
      const where = `${call.file}:${call.line}`;
      const definedAt = `${command.file}:${command.line}`;
      const expected = signatureOf(command) || "no keys";
      const keys = new Set(command.params.map((p) => p.key));
      const required = command.params.filter((p) => !p.optional);

      if (call.payload.kind === "none") {
        if (required.length > 0) {
          problems.push(
            `${where}: invoke("${call.command}") passes no payload but ${definedAt} requires ${required
              .map((p) => `"${p.key}"`)
              .join(", ")} (expects: ${expected})`,
          );
        }
        continue;
      }
      if (call.payload.kind !== "object") continue;

      for (const key of call.payload.keys) {
        if (!keys.has(key)) {
          problems.push(
            `${where}: invoke("${call.command}") passes unknown key "${key}"; ${definedAt} expects: ${expected}`,
          );
        }
      }
      if (!call.payload.open) {
        const passed = new Set(call.payload.keys);
        for (const param of required) {
          if (!passed.has(param.key)) {
            problems.push(
              `${where}: invoke("${call.command}") is missing required key "${param.key}" (Rust parameter \`${param.name}\` at ${definedAt}; expects: ${expected})`,
            );
          }
        }
      }
    }
    expect(problems).toEqual([]);
  });

  it("(d) every literal Tauri route in tests names a registered command", () => {
    const scan = scanRepository();
    const registered = new Set(scan.handlers.map((h) => h.name));
    const problems = scan.routes
      .filter((route) => !registered.has(route.command))
      .map(
        (route) =>
          `${route.file}:${route.line}: MSW route for "${route.command}" mocks a command that is not registered in ${HANDLER_LIST}; remove the stale handler or register the command`,
      );
    expect(problems).toEqual([]);
  });

  it("(e) every registered command is invoked from src/ or allowlisted", () => {
    const scan = scanRepository();
    const invokedAt = new Map<string, string>();
    for (const call of scan.invokes) {
      if (call.command && !invokedAt.has(call.command)) {
        invokedAt.set(call.command, `${call.file}:${call.line}`);
      }
    }
    const registered = new Map(scan.handlers.map((h) => [h.name, h]));
    const allowlisted = new Set(BACKEND_ONLY_OR_UNUSED);
    const problems: string[] = [];

    for (const [name, entry] of registered) {
      if (!invokedAt.has(name) && !allowlisted.has(name)) {
        const def = resolveDefinition(scan, name).command;
        const where = def
          ? `${def.file}:${def.line}`
          : `src-tauri/src/lib.rs:${entry.line}`;
        problems.push(
          `${where}: command "${name}" is registered but never invoked from src/; invoke it from the frontend, or add "${name}" to ${ALLOWLIST} if it is backend-only`,
        );
      }
    }
    for (const name of BACKEND_ONLY_OR_UNUSED) {
      if (!registered.has(name)) {
        problems.push(
          `${THIS_FILE}: "${name}" is listed in BACKEND_ONLY_OR_UNUSED but no longer registered in ${HANDLER_LIST}; remove it from the list`,
        );
      } else if (invokedAt.has(name)) {
        problems.push(
          `${invokedAt.get(name)}: "${name}" is now invoked from src/; remove it from ${ALLOWLIST}`,
        );
      }
    }
    if (allowlisted.size !== BACKEND_ONLY_OR_UNUSED.length) {
      problems.push(
        `${THIS_FILE}: BACKEND_ONLY_OR_UNUSED has duplicate entries`,
      );
    }
    expect(problems).toEqual([]);
  });
});
