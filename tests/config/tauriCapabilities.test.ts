import fs from "node:fs";
import { describe, expect, it } from "vitest";
import { listSourceFiles, readRepoJson, relativeToSrc } from "./sourceFiles";

/**
 * Tauri 2 rejects a plugin command from the webview unless the capability
 * grants a matching permission, and the frontend usually swallows that
 * rejection (`void exit(0)`), so a missing grant silently breaks a button.
 * These checks keep `src-tauri/capabilities/default.json` in sync with the
 * `@tauri-apps/plugin-*` APIs the frontend actually imports.
 *
 * `core:window:*` permissions are intentionally not modelled here.
 */

/** Wildcard used when the imported API names cannot be determined statically. */
const ALL_APIS = "*";

/**
 * `@tauri-apps/plugin-process` API → permissions that allow it (any one is
 * enough). Keep least privilege: grant the specific `allow-*` permission
 * rather than `process:default`.
 */
const PLUGIN_PROCESS_API_PERMISSIONS: Record<string, string[]> = {
  exit: ["process:allow-exit", "process:default"],
  relaunch: ["process:allow-restart", "process:default"],
};

interface Capability {
  permissions: Array<string | { identifier: string }>;
}

interface PluginImport {
  plugin: string;
  apis: string[];
  file: string;
}

// The import clause may only contain identifiers, `*`, commas, whitespace and
// one `{ ... }` group, so a match never spans several import statements.
const STATIC_IMPORT_PATTERN =
  /import\s+(type\s+)?((?:[\w$*,\s]|\{[^{}]*\})+?)\s+from\s+["']@tauri-apps\/plugin-([\w-]+)["']/g;
const DYNAMIC_IMPORT_PATTERN =
  /(?:\{([^{}]*)\}\s*=\s*await\s+)?import\(\s*["']@tauri-apps\/plugin-([\w-]+)["']\s*\)/g;

/** Parses `a, b as c, type D` into the imported (exported-side) names. */
function parseNamedSpecifiers(list: string): string[] {
  return list
    .split(",")
    .map((specifier) => specifier.trim())
    .filter((specifier) => specifier && !specifier.startsWith("type "))
    .map((specifier) => specifier.split(/\s+as\s+|\s*:\s*/)[0].trim())
    .filter(Boolean);
}

function collectPluginImports(file: string): PluginImport[] {
  const source = fs.readFileSync(file, "utf8");
  const imports: PluginImport[] = [];
  const rel = relativeToSrc(file);

  for (const match of source.matchAll(STATIC_IMPORT_PATTERN)) {
    const [, typeOnly, clause, plugin] = match;
    if (typeOnly) continue; // type-only imports never reach IPC
    const named = clause.match(/\{([\s\S]*)\}/);
    const apis = named
      ? parseNamedSpecifiers(named[1])
      : // namespace or default import: the used APIs are unknown
        [ALL_APIS];
    if (apis.length > 0) imports.push({ plugin, apis, file: rel });
  }

  for (const match of source.matchAll(DYNAMIC_IMPORT_PATTERN)) {
    const [, destructured, plugin] = match;
    const apis =
      destructured !== undefined
        ? parseNamedSpecifiers(destructured)
        : [ALL_APIS];
    imports.push({ plugin, apis, file: rel });
  }

  return imports;
}

const capability = readRepoJson<Capability>(
  "src-tauri",
  "capabilities",
  "default.json",
);
const permissions = capability.permissions.map((permission) =>
  typeof permission === "string" ? permission : permission.identifier,
);
const pluginImports = listSourceFiles().flatMap(collectPluginImports);

describe("Tauri default capability", () => {
  it("finds the plugin-process usages it is meant to guard", () => {
    // Guards the scanner itself: the DB-recovery "Quit" button imports `exit`.
    expect(pluginImports).toContainEqual(
      expect.objectContaining({
        plugin: "process",
        apis: ["exit"],
        file: "components/DatabaseUpgrade.tsx",
      }),
    );
  });

  it("every imported @tauri-apps plugin has a capability entry", () => {
    const missing = pluginImports
      .filter(
        ({ plugin }) =>
          !permissions.some((permission) =>
            permission.startsWith(`${plugin}:`),
          ),
      )
      .map(({ plugin, file }) => `@tauri-apps/plugin-${plugin} (${file})`);
    expect(missing).toEqual([]);
  });

  it("plugin-process APIs used in src are permitted", () => {
    const problems: string[] = [];
    for (const { plugin, apis, file } of pluginImports) {
      if (plugin !== "process") continue;
      const required = apis.includes(ALL_APIS)
        ? Object.keys(PLUGIN_PROCESS_API_PERMISSIONS)
        : apis;
      for (const api of required) {
        const allowedBy = PLUGIN_PROCESS_API_PERMISSIONS[api];
        if (!allowedBy) {
          problems.push(
            `${file}: unknown plugin-process API "${api}" (add it to PLUGIN_PROCESS_API_PERMISSIONS)`,
          );
        } else if (!allowedBy.some((p) => permissions.includes(p))) {
          problems.push(
            `${file}: "${api}" needs one of ${allowedBy.join(" / ")}`,
          );
        }
      }
    }
    expect(problems).toEqual([]);
  });
});
