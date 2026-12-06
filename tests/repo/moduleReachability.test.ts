import fs from "node:fs";
import path from "node:path";
import ts from "typescript";
import { describe, expect, it } from "vitest";

const REPO_ROOT = path.resolve(__dirname, "..", "..");
const SRC_DIR = path.join(REPO_ROOT, "src");
const TESTS_DIR = path.join(REPO_ROOT, "tests");

/** The renderer entry loaded by src/index.html. */
const APP_ENTRY = path.join(SRC_DIR, "main.tsx");
/** Mirrors `test.setupFiles` in vitest.config.ts. */
const TEST_SETUP_FILES = [
  path.join(TESTS_DIR, "setupGlobals.ts"),
  path.join(TESTS_DIR, "setupTests.ts"),
];

/**
 * src modules that may stay unreachable from the app entry and the tests,
 * as repo-relative POSIX paths. Every entry needs a reason.
 */
export const ALLOW_UNREACHABLE: readonly { file: string; reason: string }[] =
  [];

const CODE_EXTENSIONS = [".ts", ".tsx", ".mts", ".js", ".jsx", ".mjs"];
const PROBE_EXTENSIONS = [...CODE_EXTENSIONS, ".json", ".css"];
const INDEX_FILES = ["index.ts", "index.tsx", "index.js"];
/** Mirrors vitest's default `test.include` (`*.{test,spec}.?(c|m)[jt]s?(x)`). */
const TEST_FILE_RE = /\.(test|spec)\.[cm]?[jt]sx?$/;

const toRepoPath = (file: string) =>
  path.relative(REPO_ROOT, file).split(path.sep).join("/");

function listFiles(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? listFiles(full) : [full];
  });
}

const isFile = (file: string) =>
  fs.statSync(file, { throwIfNoEntry: false })?.isFile() ?? false;

function scriptKindFor(fileName: string): ts.ScriptKind {
  if (fileName.endsWith(".tsx")) return ts.ScriptKind.TSX;
  if (fileName.endsWith(".jsx")) return ts.ScriptKind.JSX;
  if (/\.[cm]?js$/.test(fileName)) return ts.ScriptKind.JS;
  return ts.ScriptKind.TS;
}

const literalText = (node: ts.Node | undefined) =>
  node && ts.isStringLiteralLike(node) ? node.text : undefined;

/**
 * Module specifiers referenced by a source file: static and type-only imports,
 * `export ... from`, side-effect imports, `import x = require(...)`, dynamic
 * `import(...)` (lazy chunks) and `typeof import(...)` types.
 */
function extractSpecifiers(fileName: string, source: string): string[] {
  const sourceFile = ts.createSourceFile(
    fileName,
    source,
    ts.ScriptTarget.Latest,
    false,
    scriptKindFor(fileName),
  );
  const specifiers: string[] = [];
  const add = (text: string | undefined) => {
    if (text !== undefined) specifiers.push(text);
  };

  const visit = (node: ts.Node): void => {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      add(literalText(node.moduleSpecifier));
    } else if (
      ts.isImportEqualsDeclaration(node) &&
      ts.isExternalModuleReference(node.moduleReference)
    ) {
      add(literalText(node.moduleReference.expression));
    } else if (
      ts.isCallExpression(node) &&
      node.expression.kind === ts.SyntaxKind.ImportKeyword
    ) {
      add(literalText(node.arguments[0]));
    } else if (
      ts.isImportTypeNode(node) &&
      ts.isLiteralTypeNode(node.argument)
    ) {
      add(literalText(node.argument.literal));
    }
    ts.forEachChild(node, visit);
  };
  visit(sourceFile);
  return specifiers;
}

/** Resolves like vite.config.ts: `@/` maps to src/; bare package names are skipped. */
function resolveSpecifier(
  specifier: string,
  importer: string,
): string | undefined {
  const request = specifier.replace(/[?#].*$/, "");
  let base: string;
  if (request.startsWith("@/")) {
    base = path.join(SRC_DIR, request.slice(2));
  } else if (request.startsWith("./") || request.startsWith("../")) {
    base = path.resolve(path.dirname(importer), request);
  } else {
    return undefined;
  }

  const candidates = [
    base,
    ...PROBE_EXTENSIONS.map((ext) => base + ext),
    ...INDEX_FILES.map((index) => path.join(base, index)),
  ];
  return candidates.find(isFile);
}

function collectReachable(roots: readonly string[]): {
  reachable: Set<string>;
  unresolved: string[];
} {
  const reachable = new Set<string>();
  const unresolved: string[] = [];
  const queue = [...roots];

  while (queue.length > 0) {
    const file = queue.pop()!;
    if (reachable.has(file)) continue;
    reachable.add(file);
    if (!CODE_EXTENSIONS.includes(path.extname(file))) continue;

    const source = fs.readFileSync(file, "utf8");
    for (const specifier of extractSpecifiers(file, source)) {
      const isLocal = /^(\.{1,2}\/|@\/)/.test(specifier);
      const target = resolveSpecifier(specifier, file);
      if (target) {
        queue.push(target);
      } else if (isLocal) {
        unresolved.push(`${toRepoPath(file)} -> ${specifier}`);
      }
    }
  }
  return { reachable, unresolved };
}

describe("extractSpecifiers", () => {
  it("follows every import form, including dynamic import()", () => {
    const source = [
      'import React, { lazy } from "react";',
      'import type { Foo } from "@/types/foo";',
      'import "./side-effect.css";',
      'export { bar } from "../bar";',
      'export * from "./all";',
      'import legacy = require("./legacy");',
      'const View = lazy(() => import("./views/LazyView"));',
      'type Api = typeof import("@/lib/api");',
      '// import { gone } from "./commented-out";',
      "const label = \"import x from './inside-a-string'\";",
      "export const El = () => <p>Don't import from './jsx-text'</p>;",
    ].join("\n");

    expect(extractSpecifiers("Example.tsx", source)).toEqual([
      "react",
      "@/types/foo",
      "./side-effect.css",
      "../bar",
      "./all",
      "./legacy",
      "./views/LazyView",
      "@/lib/api",
    ]);
  });
});

describe("module reachability", () => {
  const testRoots = [...listFiles(SRC_DIR), ...listFiles(TESTS_DIR)].filter(
    (file) => TEST_FILE_RE.test(file),
  );
  const { reachable, unresolved } = collectReachable([
    APP_ENTRY,
    ...TEST_SETUP_FILES,
    ...testRoots,
  ]);
  const allowed = new Set(ALLOW_UNREACHABLE.map((entry) => entry.file));

  const candidates = listFiles(SRC_DIR)
    .filter((file) => /\.tsx?$/.test(file))
    .filter((file) => !file.endsWith(".d.ts") && !TEST_FILE_RE.test(file))
    .map(toRepoPath)
    .sort();
  const reachablePaths = new Set([...reachable].map(toRepoPath));

  it("resolves every local import specifier", () => {
    expect(unresolved).toEqual([]);
  });

  it("imports every src module from src/main.tsx or a test", () => {
    const unreachable = candidates.filter(
      (file) => !reachablePaths.has(file) && !allowed.has(file),
    );
    expect(
      unreachable,
      "Unreachable modules: delete them, import them, or add them to ALLOW_UNREACHABLE with a reason",
    ).toEqual([]);
  });

  it("keeps ALLOW_UNREACHABLE free of stale entries", () => {
    const stale = ALLOW_UNREACHABLE.filter(
      (entry) =>
        !candidates.includes(entry.file) || reachablePaths.has(entry.file),
    ).map((entry) => entry.file);
    expect(stale).toEqual([]);
    for (const entry of ALLOW_UNREACHABLE) {
      expect(entry.reason.trim(), entry.file).not.toBe("");
    }
  });
});
