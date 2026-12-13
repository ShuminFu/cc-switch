import { parse as parseToml, stringify as stringifyToml } from "smol-toml";

export const GROK_BUILD_DEFAULT_MODEL = "grok-4.5";
export const GROK_BUILD_DEFAULT_API_BACKEND = "responses";
export const GROK_BUILD_DEFAULT_CONTEXT_WINDOW = 500000;

export interface GrokBuildConfigValues {
  /** Client-visible profile selected by [models].default. */
  model: string;
  /** Real model sent to the upstream provider. */
  upstreamModel?: string;
  baseUrl: string;
  name: string;
  apiKey: string;
  envKey?: string;
  apiBackend: string;
  contextWindow: number;
}

const asRecord = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;

const asString = (value: unknown, fallback = "") =>
  typeof value === "string" ? value : fallback;

export function parseGrokBuildConfig(
  configToml: string | undefined,
  fallbackName = "",
): GrokBuildConfigValues {
  const fallback: GrokBuildConfigValues = {
    model: GROK_BUILD_DEFAULT_MODEL,
    upstreamModel: GROK_BUILD_DEFAULT_MODEL,
    baseUrl: "",
    name: fallbackName,
    apiKey: "",
    apiBackend: GROK_BUILD_DEFAULT_API_BACKEND,
    contextWindow: GROK_BUILD_DEFAULT_CONTEXT_WINDOW,
  };

  if (!configToml?.trim()) return fallback;

  try {
    const root = asRecord(parseToml(configToml));
    const models = asRecord(root?.models);
    const defaultModel = asString(models?.default, GROK_BUILD_DEFAULT_MODEL);
    const modelTables = asRecord(root?.model);
    const selectedModel = asRecord(modelTables?.[defaultModel]);
    const rawContextWindow = selectedModel?.context_window;

    return {
      model: defaultModel,
      upstreamModel: asString(selectedModel?.model, defaultModel),
      baseUrl: asString(selectedModel?.base_url),
      name: asString(selectedModel?.name, fallbackName),
      apiKey: asString(selectedModel?.api_key),
      envKey: asString(selectedModel?.env_key),
      apiBackend: asString(
        selectedModel?.api_backend,
        GROK_BUILD_DEFAULT_API_BACKEND,
      ),
      contextWindow:
        typeof rawContextWindow === "number" &&
        Number.isInteger(rawContextWindow) &&
        rawContextWindow > 0
          ? rawContextWindow
          : GROK_BUILD_DEFAULT_CONTEXT_WINDOW,
    };
  } catch {
    return fallback;
  }
}

export type GrokBuildConfigUpdateResult =
  | { ok: true; config: string }
  | { ok: false; error: string };

export function buildGrokBuildConfig(values: GrokBuildConfigValues): string {
  const result = updateGrokBuildConfig(undefined, values);
  // An empty source always parses, so this branch is unreachable in practice.
  return result.ok ? result.config : "";
}

/**
 * Applies the structured Grok Build values to a parsed config object.
 * This is the semantic source of truth for {@link updateGrokBuildConfig};
 * the text edits below must produce a document that parses to exactly this.
 */
function applyGrokBuildValues(
  source: Record<string, unknown>,
  values: GrokBuildConfigValues,
): Record<string, unknown> {
  const config: Record<string, unknown> = { ...source };
  const profile = values.model.trim() || GROK_BUILD_DEFAULT_MODEL;
  const upstreamModel = values.upstreamModel?.trim() || profile;

  const existingModels = asRecord(config.models) ?? {};
  const previousProfile = asString(existingModels.default, profile);
  config.models = { ...existingModels, default: profile };

  const modelTables = asRecord(config.model) ?? {};
  const existingSelected =
    asRecord(modelTables[profile]) ??
    asRecord(modelTables[previousProfile]) ??
    {};
  const apiKey = values.apiKey.trim();
  const envKey =
    values.envKey?.trim() || asString(existingSelected.env_key).trim();
  const updatedSelected: Record<string, unknown> = {
    ...existingSelected,
    model: upstreamModel,
    base_url: values.baseUrl.trim(),
    name: values.name.trim(),
    api_backend: values.apiBackend.trim() || GROK_BUILD_DEFAULT_API_BACKEND,
    context_window:
      Number.isInteger(values.contextWindow) && values.contextWindow > 0
        ? values.contextWindow
        : GROK_BUILD_DEFAULT_CONTEXT_WINDOW,
  };
  if (apiKey) updatedSelected.api_key = apiKey;
  else delete updatedSelected.api_key;
  if (envKey) updatedSelected.env_key = envKey;
  else delete updatedSelected.env_key;

  const nextTables: Record<string, unknown> = {
    ...modelTables,
    [profile]: updatedSelected,
  };
  if (previousProfile !== profile && previousProfile in modelTables) {
    delete nextTables[previousProfile];
  }
  config.model = nextTables;
  return config;
}

const deepEqual = (a: unknown, b: unknown): boolean => {
  if (a === b) return true;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) {
      return false;
    }
    return a.every((item, index) => deepEqual(item, b[index]));
  }
  const recordA = asRecord(a);
  const recordB = asRecord(b);
  if (!recordA || !recordB) return false;
  if (a instanceof Date || b instanceof Date) return String(a) === String(b);
  const keysA = Object.keys(recordA);
  if (keysA.length !== Object.keys(recordB).length) return false;
  return keysA.every(
    (key) =>
      Object.prototype.hasOwnProperty.call(recordB, key) &&
      deepEqual(recordA[key], recordB[key]),
  );
};

// ---------- Line-based TOML editing (keeps comments and key order) ----------

const BARE_KEY_PATTERN = /^[A-Za-z0-9_-]+$/;

const formatTomlKey = (key: string): string =>
  BARE_KEY_PATTERN.test(key) ? key : JSON.stringify(key);

const formatTomlValue = (value: string | number): string =>
  typeof value === "number" ? String(value) : JSON.stringify(value);

/**
 * Parses a (possibly dotted) TOML key starting at `start`.
 * Returns the key segments and the index right after the key, or null.
 */
const parseTomlKey = (
  text: string,
  start: number,
): { segments: string[]; end: number } | null => {
  const segments: string[] = [];
  let index = start;
  const skipSpaces = () => {
    while (text[index] === " " || text[index] === "\t") index += 1;
  };
  for (;;) {
    skipSpaces();
    const char = text[index];
    if (char === '"') {
      let value = "";
      index += 1;
      while (index < text.length && text[index] !== '"') {
        if (text[index] === "\\") {
          const escaped = text.slice(index, index + 2);
          try {
            value += JSON.parse(`"${escaped}"`);
          } catch {
            return null;
          }
          index += 2;
          continue;
        }
        value += text[index];
        index += 1;
      }
      if (text[index] !== '"') return null;
      index += 1;
      segments.push(value);
    } else if (char === "'") {
      const close = text.indexOf("'", index + 1);
      if (close < 0) return null;
      segments.push(text.slice(index + 1, close));
      index = close + 1;
    } else {
      const match = /^[A-Za-z0-9_-]+/.exec(text.slice(index));
      if (!match) return null;
      segments.push(match[0]);
      index += match[0].length;
    }
    skipSpaces();
    if (text[index] !== ".") break;
    index += 1;
  }
  return { segments, end: index };
};

const samePath = (a: string[], b: string[]) =>
  a.length === b.length && a.every((segment, index) => segment === b[index]);

type TomlLineKind =
  | { kind: "header"; path: string[] }
  | { kind: "arrayHeader" }
  | { kind: "assignment"; key: string[]; valueStart: number }
  | { kind: "other" };

const classifyTomlLine = (line: string): TomlLineKind => {
  const trimmed = line.trimStart();
  if (trimmed.startsWith("[[")) return { kind: "arrayHeader" };
  if (trimmed.startsWith("[")) {
    const offset = line.length - trimmed.length + 1;
    const key = parseTomlKey(line, offset);
    if (key && /^\s*\]\s*(#.*)?\r?$/.test(line.slice(key.end))) {
      return { kind: "header", path: key.segments };
    }
    return { kind: "other" };
  }
  if (trimmed === "" || trimmed.startsWith("#")) return { kind: "other" };
  const key = parseTomlKey(line, 0);
  if (key && line[key.end] === "=") {
    return { kind: "assignment", key: key.segments, valueStart: key.end + 1 };
  }
  return { kind: "other" };
};

/** Returns the index just past a single-line TOML value, or null if unsupported. */
const findValueEnd = (line: string, valueStart: number): number | null => {
  let index = valueStart;
  while (line[index] === " " || line[index] === "\t") index += 1;
  if (line.startsWith('"""', index) || line.startsWith("'''", index)) {
    return null;
  }
  const char = line[index];
  if (char === '"') {
    index += 1;
    while (index < line.length && line[index] !== '"') {
      index += line[index] === "\\" ? 2 : 1;
    }
    return line[index] === '"' ? index + 1 : null;
  }
  if (char === "'") {
    const close = line.indexOf("'", index + 1);
    return close < 0 ? null : close + 1;
  }
  if (char === "[" || char === "{") return null;
  const match = /^[^\s#]+/.exec(line.slice(index));
  return match ? index + match[0].length : null;
};

interface TomlLineInfo {
  line: string;
  info: TomlLineKind;
}

const analyzeTomlLines = (lines: string[]): TomlLineInfo[] => {
  let inMultiline: '"""' | "'''" | null = null;
  return lines.map((line) => {
    const startedInside = inMultiline !== null;
    // Track multi-line strings so their contents are never treated as keys.
    let index = 0;
    while (index < line.length) {
      if (inMultiline) {
        const close = line.indexOf(inMultiline, index);
        if (close < 0) break;
        index = close + 3;
        inMultiline = null;
        continue;
      }
      const nextBasic = line.indexOf('"""', index);
      const nextLiteral = line.indexOf("'''", index);
      const candidates = [nextBasic, nextLiteral].filter((value) => value >= 0);
      if (candidates.length === 0) break;
      const next = Math.min(...candidates);
      inMultiline = next === nextBasic ? '"""' : "'''";
      index = next + 3;
    }
    return {
      line,
      info: startedInside
        ? ({ kind: "other" } as const)
        : classifyTomlLine(line),
    };
  });
};

class TomlTextEditor {
  private lines: string[];

  constructor(text: string) {
    this.lines = text.split("\n");
  }

  toString(): string {
    return this.lines.join("\n");
  }

  /** [headerIndex, endExclusive) of a `[path]` table, or null. */
  private findTable(path: string[]): [number, number] | null {
    const analyzed = analyzeTomlLines(this.lines);
    const start = analyzed.findIndex(
      ({ info }) => info.kind === "header" && samePath(info.path, path),
    );
    if (start < 0) return null;
    let end = start + 1;
    while (
      end < analyzed.length &&
      analyzed[end].info.kind !== "header" &&
      analyzed[end].info.kind !== "arrayHeader"
    ) {
      end += 1;
    }
    return [start, end];
  }

  hasTable(path: string[]): boolean {
    return this.findTable(path) !== null;
  }

  renameTable(from: string[], to: string[]): boolean {
    const range = this.findTable(from);
    if (!range) return false;
    const line = this.lines[range[0]];
    const indent = /^\s*/.exec(line)?.[0] ?? "";
    const comment = /\]\s*(#.*)$/.exec(line)?.[1];
    this.lines[range[0]] =
      `${indent}[${to.map(formatTomlKey).join(".")}]${comment ? ` ${comment}` : ""}`;
    return true;
  }

  removeTable(path: string[]): void {
    const range = this.findTable(path);
    if (!range) return;
    this.lines.splice(range[0], range[1] - range[0]);
  }

  /** Sets `key = value` inside `[table]`, creating the key or table if needed. */
  set(table: string[], key: string, value: string | number): boolean {
    const rendered = formatTomlValue(value);
    let range = this.findTable(table);
    if (!range) {
      while (this.lines.length > 0 && this.lines.at(-1)?.trim() === "") {
        this.lines.pop();
      }
      if (this.lines.length > 0) this.lines.push("");
      this.lines.push(`[${table.map(formatTomlKey).join(".")}]`, "");
      range = [this.lines.length - 2, this.lines.length - 1];
    }
    const analyzed = analyzeTomlLines(this.lines);
    for (let index = range[0] + 1; index < range[1]; index += 1) {
      const { line, info } = analyzed[index];
      if (info.kind !== "assignment" || !samePath(info.key, [key])) continue;
      const valueEnd = findValueEnd(line, info.valueStart);
      if (valueEnd === null) return false;
      let valueStart = info.valueStart;
      while (line[valueStart] === " " || line[valueStart] === "\t") {
        valueStart += 1;
      }
      this.lines[index] =
        line.slice(0, valueStart) + rendered + line.slice(valueEnd);
      return true;
    }
    let insertAt = range[1];
    while (insertAt > range[0] + 1 && this.lines[insertAt - 1].trim() === "") {
      insertAt -= 1;
    }
    this.lines.splice(insertAt, 0, `${formatTomlKey(key)} = ${rendered}`);
    return true;
  }

  /** Removes `key` from `[table]` if present. */
  remove(table: string[], key: string): boolean {
    const range = this.findTable(table);
    if (!range) return true;
    const analyzed = analyzeTomlLines(this.lines);
    for (let index = range[0] + 1; index < range[1]; index += 1) {
      const { line, info } = analyzed[index];
      if (info.kind !== "assignment" || !samePath(info.key, [key])) continue;
      if (findValueEnd(line, info.valueStart) === null) return false;
      this.lines.splice(index, 1);
      return true;
    }
    return true;
  }
}

/**
 * Applies the structured edit as targeted line edits so that comments, key
 * order and unrelated tables stay untouched. Returns null if the document uses
 * a layout the line editor does not handle.
 */
function editGrokBuildConfigText(
  configToml: string,
  source: Record<string, unknown>,
  target: Record<string, unknown>,
): string | null {
  const previousProfile = asString(asRecord(source.models)?.default);
  const profile = asString(asRecord(target.models)?.default);
  const selected = asRecord(asRecord(target.model)?.[profile]) ?? {};
  const editor = new TomlTextEditor(configToml);
  const profilePath = ["model", profile];
  const previousPath = ["model", previousProfile];

  if (previousProfile && previousProfile !== profile) {
    if (editor.hasTable(profilePath)) {
      editor.removeTable(previousPath);
    } else {
      editor.renameTable(previousPath, profilePath);
    }
  }

  if (!editor.set(["models"], "default", profile)) return null;
  for (const field of [
    "model",
    "base_url",
    "name",
    "api_key",
    "env_key",
    "api_backend",
    "context_window",
  ]) {
    const value = selected[field];
    const ok =
      typeof value === "string" || typeof value === "number"
        ? editor.set(profilePath, field, value)
        : editor.remove(profilePath, field);
    if (!ok) return null;
  }

  const text = editor.toString();
  return text.endsWith("\n") ? text : `${text}\n`;
}

/**
 * Writes the structured Grok Build values into a config.toml.
 *
 * - Malformed TOML is reported as an error instead of being replaced by a
 *   freshly generated config.
 * - When the values already match, the input text is returned byte-for-byte.
 * - Otherwise only the affected keys are edited in place, so comments, key
 *   order and unrelated tables survive. A full re-serialisation is used only
 *   as a last resort when the document layout cannot be edited line by line.
 */
export function updateGrokBuildConfig(
  configToml: string | undefined,
  values: GrokBuildConfigValues,
): GrokBuildConfigUpdateResult {
  let source: Record<string, unknown>;
  try {
    source = asRecord(configToml?.trim() ? parseToml(configToml) : {}) ?? {};
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Invalid TOML",
    };
  }

  const target = applyGrokBuildValues(source, values);
  if (configToml?.trim() && deepEqual(source, target)) {
    return { ok: true, config: configToml };
  }

  const edited = editGrokBuildConfigText(configToml ?? "", source, target);
  if (edited !== null) {
    try {
      if (deepEqual(parseToml(edited), target)) {
        return { ok: true, config: edited };
      }
    } catch {
      // Fall through to the full re-serialisation below.
    }
  }

  return { ok: true, config: `${stringifyToml(target).trim()}\n` };
}

export function validateGrokBuildConfig(configToml: string): string | null {
  if (!configToml.trim()) return "config.toml must not be empty";
  try {
    const root = asRecord(parseToml(configToml));
    const models = asRecord(root?.models);
    const profile = asString(models?.default).trim();
    const selected = asRecord(asRecord(root?.model)?.[profile]);
    if (!profile || !selected) return "Missing [models] default model table";
    for (const field of ["model", "base_url", "name", "api_backend"]) {
      if (!asString(selected[field]).trim()) return `Missing ${field}`;
    }
    if (
      !asString(selected.api_key).trim() &&
      !asString(selected.env_key).trim()
    ) {
      return "Missing api_key or env_key";
    }
    const contextWindow = selected.context_window;
    if (
      typeof contextWindow !== "number" ||
      !Number.isInteger(contextWindow) ||
      contextWindow <= 0
    ) {
      return "context_window must be a positive integer";
    }
    return null;
  } catch (error) {
    return error instanceof Error ? error.message : "Invalid TOML";
  }
}

export function extractGrokBuildBaseUrl(configToml: string): string {
  return parseGrokBuildConfig(configToml).baseUrl;
}
