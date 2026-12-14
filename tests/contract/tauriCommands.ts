import fs from "node:fs";
import path from "node:path";

/** Matches `invoke("cmd"` and `invoke<T>(\n  "cmd"` (generic args without parentheses). */
const INVOKE_LITERAL =
  /\binvoke\b(?:<[^()]*?>)?\(\s*["'`]([A-Za-z_][A-Za-z0-9_]*)["'`]/g;
/** Matches an invoke whose first argument is not a string literal. */
const INVOKE_NON_LITERAL = /\binvoke\b(?:<[^()]*?>)?\(\s*(?![\s"'`)])/g;
/** Matches MSW handler URLs such as `${TAURI_ENDPOINT}/get_providers`. */
const MSW_COMMAND_URL =
  /(?:\$\{TAURI_ENDPOINT\}|http:\/\/tauri\.local)\/([A-Za-z_][A-Za-z0-9_]*)\b/g;

export function extractInvokedCommands(source: string): string[] {
  return [...source.matchAll(INVOKE_LITERAL)].map((m) => m[1]);
}

export function countNonLiteralInvokes(source: string): number {
  return [...source.matchAll(INVOKE_NON_LITERAL)].length;
}

export function extractMswCommands(source: string): string[] {
  return [...source.matchAll(MSW_COMMAND_URL)].map((m) => m[1]);
}

/** Parses the command list of `tauri::generate_handler![ ... ]` (src-tauri/src/commands/registry.rs). */
export function extractRegisteredCommands(libRs: string): string[] {
  const start = libRs.indexOf("generate_handler![");
  if (start === -1) {
    throw new Error("generate_handler![ not found in the command registry");
  }
  const end = libRs.indexOf("]", start);
  const body = libRs
    .slice(start + "generate_handler![".length, end)
    .replace(/\/\/.*$/gm, "")
    .replace(/\/\*[\s\S]*?\*\//g, "");
  return body
    .split(",")
    .map((entry) => entry.trim())
    .filter(Boolean)
    .map((entry) => entry.split("::").pop()!);
}

export interface ContractInput {
  invoked: Iterable<string>;
  registered: Iterable<string>;
  mocked: Iterable<string>;
  /** Registered commands that are intentionally not invoked by src, with a reason. */
  unusedAllowlist: Record<string, string>;
}

export interface ContractViolations {
  /** invoke("x") in src but x is not in generate_handler! */
  invokedButNotRegistered: string[];
  /** MSW mocks a command that does not exist in generate_handler! */
  mockedButNotRegistered: string[];
  /** Registered but never invoked from src and not allowlisted. */
  registeredButUnused: string[];
  /** Allowlist entries that are no longer registered or are now invoked. */
  staleAllowlist: string[];
}

export function checkContract(input: ContractInput): ContractViolations {
  const invoked = new Set(input.invoked);
  const registered = new Set(input.registered);
  const mocked = new Set(input.mocked);
  const allow = input.unusedAllowlist;
  const sorted = (values: Iterable<string>) => [...values].sort();
  return {
    invokedButNotRegistered: sorted(
      [...invoked].filter((c) => !registered.has(c)),
    ),
    mockedButNotRegistered: sorted(
      [...mocked].filter((c) => !registered.has(c)),
    ),
    registeredButUnused: sorted(
      [...registered].filter((c) => !invoked.has(c) && !(c in allow)),
    ),
    staleAllowlist: sorted(
      Object.keys(allow).filter((c) => !registered.has(c) || invoked.has(c)),
    ),
  };
}

export function listFiles(dir: string, pattern: RegExp): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      return entry.name === "node_modules" ? [] : listFiles(full, pattern);
    }
    return pattern.test(entry.name) ? [full] : [];
  });
}
