/**
 * CCS-616 acceptance: renaming a field of a Rust IPC type fails the frontend
 * typecheck.
 *
 * `cargo test` keeps src/types/generated/ipc.ts in sync with the Rust serde
 * types, so a Rust rename becomes a rename in that file. These tests apply
 * such a rename to the generated file in memory and typecheck real frontend
 * files against it: a plain re-exported type (`ProviderStats`) and a refined
 * one (`QuickSwitchEntry`, see src/types/refine.ts).
 */
import fs from "node:fs";
import path from "node:path";
import ts from "typescript";
import { describe, expect, it } from "vitest";

const ROOT = path.resolve(__dirname, "../..");
const GENERATED = path.join(ROOT, "src/types/generated/ipc.ts");

function compilerOptions(): ts.CompilerOptions {
  const configPath = path.join(ROOT, "tsconfig.json");
  const { config } = ts.readConfigFile(configPath, ts.sys.readFile);
  const parsed = ts.parseJsonConfigFileContent(config, ts.sys, ROOT);
  return { ...parsed.options, noEmit: true, types: [] };
}

/** Rewrites `field` of `typeName` in the generated file, as cargo would. */
function renameField(
  source: string,
  typeName: string,
  field: string,
  renamed: string,
): string {
  const start = source.indexOf(`export type ${typeName} = {`);
  expect(start).toBeGreaterThanOrEqual(0);
  const end = source.indexOf("};", start);
  const decl = source.slice(start, end);
  expect(decl).toContain(`  ${field}`);
  return (
    source.slice(0, start) +
    decl.replace(`  ${field}`, `  ${renamed}`) +
    source.slice(end)
  );
}

/** Typecheck errors of `files` with the generated file replaced. */
function typecheck(files: string[], generated: string): string[] {
  const options = compilerOptions();
  const host = ts.createCompilerHost(options);
  const readFile = host.readFile.bind(host);
  host.readFile = (fileName) =>
    path.resolve(fileName) === GENERATED ? generated : readFile(fileName);
  const getSourceFile = host.getSourceFile.bind(host);
  host.getSourceFile = (fileName, languageVersion, onError) =>
    path.resolve(fileName) === GENERATED
      ? ts.createSourceFile(fileName, generated, languageVersion, true)
      : getSourceFile(fileName, languageVersion, onError);
  const program = ts.createProgram(
    files.map((f) => path.join(ROOT, f)),
    options,
    host,
  );
  return ts
    .getPreEmitDiagnostics(program)
    .map((d) => ts.flattenDiagnosticMessageText(d.messageText, "\n"));
}

describe("generated IPC types (CCS-616)", () => {
  const original = fs.readFileSync(GENERATED, "utf8");
  const files = [
    "src/vite-env.d.ts",
    "src/components/usage/ProviderStatsTable.tsx",
    "src/components/miniSwitcher/MiniSwitcher.tsx",
  ];

  it("typecheck the frontend as generated", () => {
    expect(typecheck(files, original)).toEqual([]);
  }, 60_000);

  it("fail the typecheck when a re-exported type's field is renamed", () => {
    const errors = typecheck(
      files,
      renameField(original, "ProviderStats", "successRate", "successRatio"),
    );
    expect(errors.join("\n")).toContain("successRate");
  }, 60_000);

  it("fail the typecheck when a refined type's field is renamed", () => {
    const errors = typecheck(
      files,
      renameField(original, "QuickSwitchEntry", "appType", "app"),
    );
    expect(errors.join("\n")).toContain("appType");
  }, 60_000);
});
