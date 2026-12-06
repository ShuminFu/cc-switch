import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Guards that every Tauri plugin / window API the frontend calls is granted by
 * `src-tauri/capabilities/default.json`. A missing permission is only reported
 * at runtime as a rejected `invoke`, which is easy to swallow (`void exit(0)`).
 */

const REPO_ROOT = path.resolve(__dirname, "..", "..");
const SRC_DIR = path.join(REPO_ROOT, "src");
const CAPABILITY_FILE = path.join(
  REPO_ROOT,
  "src-tauri",
  "capabilities",
  "default.json",
);

/**
 * `<plugin>:default` permission sets, copied from `permissions/default.toml`
 * of the plugin versions locked in `src-tauri/Cargo.lock`
 * (`src-tauri/gen/schemas` is gitignored, so it cannot be read here).
 * `core:default` is not expanded: window getters/listeners it covers are
 * listed in CORE_DEFAULT_WINDOW_METHODS instead.
 */
export const DEFAULT_SETS: Record<string, readonly string[]> = {
  // tauri-plugin-process 2.3.1
  "process:default": ["process:allow-exit", "process:allow-restart"],
  // tauri-plugin-dialog 2.6.0
  "dialog:default": [
    "dialog:allow-ask",
    "dialog:allow-confirm",
    "dialog:allow-message",
    "dialog:allow-save",
    "dialog:allow-open",
  ],
  // tauri-plugin-updater 2.10.0
  "updater:default": [
    "updater:allow-check",
    "updater:allow-download",
    "updater:allow-install",
    "updater:allow-download-and-install",
  ],
  // tauri-plugin-opener 2.5.3
  "opener:default": [
    "opener:allow-open-url",
    "opener:allow-reveal-item-in-dir",
    "opener:allow-default-urls",
  ],
};

/** Permission required by each function imported from `@tauri-apps/plugin-*`. */
export const PLUGIN_FN_PERMISSIONS: Record<string, Record<string, string>> = {
  "plugin-process": {
    exit: "process:allow-exit",
    relaunch: "process:allow-restart",
  },
  "plugin-dialog": {
    message: "dialog:allow-message",
    ask: "dialog:allow-ask",
    confirm: "dialog:allow-confirm",
    open: "dialog:allow-open",
    save: "dialog:allow-save",
  },
  "plugin-updater": {
    check: "updater:allow-check",
  },
  "plugin-opener": {
    openUrl: "opener:allow-open-url",
    openPath: "opener:allow-open-path",
    revealItemInDir: "opener:allow-reveal-item-in-dir",
  },
};

/**
 * tauri-plugin-dialog's init script replaces `window.alert` with
 * `plugin:dialog|message` and `window.confirm` with `plugin:dialog|confirm`.
 */
export const GLOBAL_DIALOG_PERMISSIONS: Record<string, string> = {
  alert: "dialog:allow-message",
  confirm: "dialog:allow-confirm",
};

/** `getCurrentWindow()` methods that need an explicit capability entry. */
export const WINDOW_METHOD_PERMISSIONS: Record<string, string> = {
  minimize: "core:window:allow-minimize",
  toggleMaximize: "core:window:allow-toggle-maximize",
  close: "core:window:allow-close",
  setDecorations: "core:window:allow-set-decorations",
  startDragging: "core:window:allow-start-dragging",
};

/**
 * `getCurrentWindow()` getters and event listeners already covered by
 * `core:default` (`core:window:default` / `core:event:default`).
 */
export const CORE_DEFAULT_WINDOW_METHODS: ReadonlySet<string> = new Set([
  "scaleFactor",
  "innerPosition",
  "outerPosition",
  "innerSize",
  "outerSize",
  "isFullscreen",
  "isMinimized",
  "isMaximized",
  "isFocused",
  "isDecorated",
  "isResizable",
  "isMaximizable",
  "isMinimizable",
  "isClosable",
  "isVisible",
  "isEnabled",
  "isAlwaysOnTop",
  "title",
  "theme",
  "listen",
  "once",
  "emit",
  "emitTo",
  "onResized",
  "onMoved",
  "onFocusChanged",
  "onScaleFactorChanged",
  "onThemeChanged",
]);

const DRAG_REGION_ATTRIBUTE = "data-tauri-drag-region";
const DRAG_REGION_PERMISSION = "core:window:allow-start-dragging";

export interface SourceFile {
  /** Repo-relative POSIX path, used in failure messages. */
  file: string;
  text: string;
}

export interface PluginImport {
  plugin: string;
  fn: string;
}

type CapabilityPermission = string | { identifier: string };

export function loadGrantedPermissions(
  capabilityFile = CAPABILITY_FILE,
): Set<string> {
  const capability = JSON.parse(fs.readFileSync(capabilityFile, "utf8")) as {
    permissions: CapabilityPermission[];
  };
  const granted = new Set<string>();
  for (const entry of capability.permissions) {
    const id = typeof entry === "string" ? entry : entry.identifier;
    granted.add(id);
    if (id === "core:default" || !id.endsWith(":default")) continue;
    const expanded = DEFAULT_SETS[id];
    if (!expanded) {
      throw new Error(
        `${relative(capabilityFile)} grants ${id}: add ${id} to DEFAULT_SETS (copy permissions/default.toml of the locked plugin version)`,
      );
    }
    for (const permission of expanded) granted.add(permission);
  }
  return granted;
}

export function listSourceFiles(dir = SRC_DIR): SourceFile[] {
  const files: SourceFile[] = [];
  const walk = (current: string) => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const full = path.join(current, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (
        /\.(ts|tsx)$/.test(entry.name) &&
        !/\.test\.(ts|tsx)$/.test(entry.name)
      ) {
        files.push({
          file: relative(full),
          text: fs.readFileSync(full, "utf8"),
        });
      }
    }
  };
  walk(dir);
  return files.sort((a, b) => a.file.localeCompare(b.file));
}

function relative(file: string): string {
  return path.relative(REPO_ROOT, file).split(path.sep).join("/");
}

/** Imported (not local) names of a `{ a, b as c, type T }` specifier list. */
function importedNames(specifiers: string, separator: RegExp): string[] {
  return specifiers
    .split(",")
    .map((specifier) => specifier.trim())
    .filter((specifier) => specifier && !specifier.startsWith("type "))
    .map((specifier) => specifier.split(separator)[0].trim());
}

const PLUGIN_MODULE = String.raw`["']@tauri-apps\/(plugin-[\w-]+)["']`;
const STATIC_PLUGIN_IMPORT = new RegExp(
  String.raw`\bimport\s+(type\s+)?\{([^{}]*)\}\s*from\s*${PLUGIN_MODULE}`,
  "g",
);
const DYNAMIC_PLUGIN_IMPORT = new RegExp(
  String.raw`\{([^{}]*)\}\s*=\s*await\s+import\(\s*${PLUGIN_MODULE}\s*\)`,
  "g",
);
const ANY_PLUGIN_MODULE = new RegExp(PLUGIN_MODULE, "g");

/**
 * Named imports from `@tauri-apps/plugin-*`, both static
 * (`import { a, b as c } from "..."`) and destructured dynamic
 * (`const { a } = await import("...")`). Any other reference to a plugin
 * module (namespace/default import, re-export, non-destructured dynamic
 * import) is returned in `unsupported`, since its calls cannot be mapped.
 */
export function collectPluginImports(text: string): {
  imports: PluginImport[];
  unsupported: string[];
} {
  const imports: PluginImport[] = [];
  const unrecognized = new Map<string, number>();
  for (const match of text.matchAll(ANY_PLUGIN_MODULE)) {
    unrecognized.set(match[1], (unrecognized.get(match[1]) ?? 0) + 1);
  }
  const recognize = (plugin: string) =>
    unrecognized.set(plugin, (unrecognized.get(plugin) ?? 0) - 1);

  for (const match of text.matchAll(STATIC_PLUGIN_IMPORT)) {
    recognize(match[3]);
    if (match[1]) continue; // `import type { ... }` has no runtime calls
    for (const fn of importedNames(match[2], /\s+as\s+/)) {
      imports.push({ plugin: match[3], fn });
    }
  }
  for (const match of text.matchAll(DYNAMIC_PLUGIN_IMPORT)) {
    recognize(match[2]);
    for (const fn of importedNames(match[1], /\s*:\s*/)) {
      imports.push({ plugin: match[2], fn });
    }
  }

  const unsupported = [...unrecognized]
    .filter(([, count]) => count > 0)
    .map(([plugin]) => plugin);
  return { imports, unsupported };
}

/** Bare or `window.`-qualified `alert(...)` / `confirm(...)` calls. */
export function collectGlobalDialogCalls(text: string): string[] {
  const calls = new Set<string>();
  for (const match of text.matchAll(
    /(?<![\w$.])(?:window\s*\.\s*)?(alert|confirm)\s*\(/g,
  )) {
    calls.add(match[1]);
  }
  return [...calls];
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** `.` or `?.` member access, optionally spread over lines. */
const MEMBER_ACCESS = String.raw`\s*\??\.\s*`;

/**
 * Methods called on `getCurrentWindow()` directly or on identifiers declared
 * from it (`const w = getCurrentWindow()`, `const w: Window = ...`), in files
 * importing from `@tauri-apps/api/window`. Every other `getCurrentWindow()`
 * call (destructuring, passing the window to a helper, later reassignment,
 * ...) is counted in `untraced`, since the methods called on it cannot be
 * mapped.
 */
export function collectWindowMethodCalls(text: string): {
  methods: string[];
  untraced: number;
} {
  const methods = new Set<string>();
  const factories = new Set<string>();
  for (const match of text.matchAll(
    /\bimport\s+\{([^{}]*)\}\s*from\s*["']@tauri-apps\/api\/window["']/g,
  )) {
    for (const specifier of match[1].split(",")) {
      const [imported, local] = specifier.trim().split(/\s+as\s+/);
      if (imported === "getCurrentWindow") factories.add(local ?? imported);
    }
  }

  let untraced = 0;
  const handles = new Set<string>();
  for (const factory of factories) {
    const call = String.raw`(?<![\w$.])${escapeRegExp(factory)}\s*\(\s*\)`;
    untraced += [...text.matchAll(new RegExp(call, "g"))].length;
    for (const match of text.matchAll(
      new RegExp(String.raw`${call}${MEMBER_ACCESS}(\w+)\s*\(`, "g"),
    )) {
      untraced--;
      methods.add(match[1]);
    }
    for (const match of text.matchAll(
      new RegExp(
        String.raw`\b(?:const|let|var)\s+([\w$]+)\s*(?::[^=;]+)?=\s*(?:await\s+)?${call}(?!${MEMBER_ACCESS})`,
        "g",
      ),
    )) {
      untraced--;
      handles.add(match[1]);
    }
  }
  for (const handle of handles) {
    for (const match of text.matchAll(
      new RegExp(
        String.raw`(?<![\w$.])${escapeRegExp(handle)}${MEMBER_ACCESS}(\w+)\s*\(`,
        "g",
      ),
    )) {
      methods.add(match[1]);
    }
  }
  return { methods: [...methods], untraced };
}

/** Permission -> files that need it. */
type Requirements = Map<string, Set<string>>;

function requirePermission(
  requirements: Requirements,
  permission: string,
  file: string,
) {
  const files = requirements.get(permission) ?? new Set<string>();
  files.add(file);
  requirements.set(permission, files);
}

export function missingPermissions(
  requirements: Requirements,
  granted: Set<string>,
): string[] {
  return [...requirements]
    .filter(([permission]) => !granted.has(permission))
    .map(
      ([permission, files]) =>
        `${relative(CAPABILITY_FILE)} is missing "${permission}" (required by ${[...files].sort().join(", ")})`,
    )
    .sort();
}

describe("Tauri capabilities cover frontend API usage", () => {
  const granted = loadGrantedPermissions();
  const sources = listSourceFiles();

  it("scans the frontend sources", () => {
    expect(sources.length).toBeGreaterThan(0);
  });

  it("plugin function imports are permitted", () => {
    const problems: string[] = [];
    const requirements: Requirements = new Map();

    for (const { file, text } of sources) {
      const { imports, unsupported } = collectPluginImports(text);
      for (const plugin of unsupported) {
        problems.push(
          `${file}: import @tauri-apps/${plugin} with named imports (import { fn } from ... / const { fn } = await import(...)) so its permissions can be checked`,
        );
      }
      for (const { plugin, fn } of imports) {
        const permission = PLUGIN_FN_PERMISSIONS[plugin]?.[fn];
        if (!permission) {
          problems.push(
            `${file}: add ${plugin}.${fn} to PLUGIN_FN_PERMISSIONS`,
          );
          continue;
        }
        requirePermission(requirements, permission, file);
      }
      for (const fn of collectGlobalDialogCalls(text)) {
        requirePermission(requirements, GLOBAL_DIALOG_PERMISSIONS[fn], file);
      }
    }

    problems.push(...missingPermissions(requirements, granted));
    expect(problems).toEqual([]);
  });

  it("getCurrentWindow() mutator calls are permitted", () => {
    const problems: string[] = [];
    const requirements: Requirements = new Map();

    for (const { file, text } of sources) {
      if (!/["']@tauri-apps\/api\/window["']/.test(text)) continue;
      const { methods, untraced } = collectWindowMethodCalls(text);
      if (untraced > 0) {
        problems.push(
          `${file}: call methods on getCurrentWindow() directly or on a variable declared from it (const win = getCurrentWindow()) so its permissions can be checked`,
        );
      }
      for (const method of methods) {
        const permission = WINDOW_METHOD_PERMISSIONS[method];
        if (permission) {
          requirePermission(requirements, permission, file);
        } else if (!CORE_DEFAULT_WINDOW_METHODS.has(method)) {
          problems.push(
            `${file}: add getCurrentWindow().${method} to WINDOW_METHOD_PERMISSIONS (with its core:window:allow-* permission) or, if core:default covers it, to CORE_DEFAULT_WINDOW_METHODS`,
          );
        }
      }
    }

    problems.push(...missingPermissions(requirements, granted));
    expect(problems).toEqual([]);
  });

  it("drag-region implies allow-start-dragging", () => {
    const requirements: Requirements = new Map();
    for (const { file, text } of sources) {
      if (text.includes(DRAG_REGION_ATTRIBUTE)) {
        requirePermission(requirements, DRAG_REGION_PERMISSION, file);
      }
    }

    expect(missingPermissions(requirements, granted)).toEqual([]);
  });
});

describe("capability scanner", () => {
  const WINDOW_IMPORT = `import { getCurrentWindow } from "@tauri-apps/api/window";\n`;

  it("maps static, aliased and dynamic plugin imports and flags the rest", () => {
    expect(
      collectPluginImports(
        `import { exit as quit, type Foo } from "@tauri-apps/plugin-process";\n` +
          `import type { Update } from "@tauri-apps/plugin-updater";\n` +
          `const { check: doCheck } = await import(\n  "@tauri-apps/plugin-updater"\n);`,
      ),
    ).toEqual({
      imports: [
        { plugin: "plugin-process", fn: "exit" },
        { plugin: "plugin-updater", fn: "check" },
      ],
      unsupported: [],
    });
    expect(
      collectPluginImports(
        `import * as dialog from "@tauri-apps/plugin-dialog";\n` +
          `const mod = await import("@tauri-apps/plugin-opener");`,
      ).unsupported,
    ).toEqual(["plugin-dialog", "plugin-opener"]);
  });

  it("traces window methods through handles, ?. and type annotations", () => {
    expect(
      collectWindowMethodCalls(
        WINDOW_IMPORT +
          `await getCurrentWindow()?.minimize();\n` +
          `const win: Window = getCurrentWindow();\n` +
          `await win?.close();\n` +
          `const handle = getCurrentWindow()\nawait handle\n  .hide();`,
      ),
    ).toEqual({ methods: ["minimize", "close", "hide"], untraced: 0 });
  });

  it("counts getCurrentWindow() calls whose methods cannot be traced", () => {
    expect(
      collectWindowMethodCalls(
        WINDOW_IMPORT +
          `const { minimize } = getCurrentWindow();\n` +
          `setup(getCurrentWindow());`,
      ),
    ).toEqual({ methods: [], untraced: 2 });
  });

  it("treats global alert/confirm as dialog plugin calls", () => {
    expect(
      collectGlobalDialogCalls(
        `alert("a");\nwindow.confirm("b");\ntoast.alert("c");\nonConfirm();`,
      ),
    ).toEqual(["alert", "confirm"]);
  });
});
