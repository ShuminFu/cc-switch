import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

/**
 * Contract check between the frontend and src-tauri/capabilities/default.json.
 *
 * Tauri rejects plugin / core commands that the window's capability does not
 * grant, and the rejected promise is easy to swallow (e.g. the database-upgrade
 * Quit button silently did nothing because only process:allow-restart was
 * granted). This test maps every Tauri JS API the frontend imports to the
 * permission it needs and asserts the capability grants it.
 *
 * The permission names and default sets below mirror the ACL manifests that
 * `tauri build` writes to src-tauri/gen/schemas/acl-manifests.json (gitignored).
 * When the frontend starts using a new API, add it to REQUIRED_PERMISSION.
 */

const ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);
const SRC_DIR = path.join(ROOT, "src");
const CAPABILITY_FILE = path.join(
  ROOT,
  "src-tauri",
  "capabilities",
  "default.json",
);
const ACL_MANIFEST_FILE = path.join(
  ROOT,
  "src-tauri",
  "gen",
  "schemas",
  "acl-manifests.json",
);

/** module -> exported API -> required permission (null = no IPC command) */
const REQUIRED_PERMISSION: Record<string, Record<string, string | null>> = {
  "@tauri-apps/plugin-process": {
    exit: "process:allow-exit",
    relaunch: "process:allow-restart",
  },
  "@tauri-apps/plugin-dialog": {
    ask: "dialog:allow-ask",
    confirm: "dialog:allow-confirm",
    message: "dialog:allow-message",
    open: "dialog:allow-open",
    save: "dialog:allow-save",
  },
  "@tauri-apps/plugin-updater": {
    // check() returns an Update whose download/install methods are covered
    // by updater:default together with allow-check.
    check: "updater:allow-check",
  },
  "@tauri-apps/plugin-opener": {
    openUrl: "opener:allow-open-url",
    openPath: "opener:allow-open-path",
    revealItemInDir: "opener:allow-reveal-item-in-dir",
  },
  "@tauri-apps/api/event": {
    listen: "core:event:allow-listen",
    once: "core:event:allow-listen",
    emit: "core:event:allow-emit",
    emitTo: "core:event:allow-emit-to",
    UnlistenFn: null,
  },
  "@tauri-apps/api/app": {
    getVersion: "core:app:allow-version",
    getName: "core:app:allow-name",
    getTauriVersion: "core:app:allow-tauri-version",
  },
  "@tauri-apps/api/path": {
    homeDir: "core:path:allow-resolve-directory",
    join: "core:path:allow-join",
  },
  "@tauri-apps/api/core": {
    // invoke() targets app commands, which are not gated by capabilities here.
    invoke: null,
    convertFileSrc: null,
    isTauri: null,
  },
  "@tauri-apps/api/window": {
    getCurrentWindow: null,
  },
};

/** Window methods (called on getCurrentWindow()) -> required permission */
const WINDOW_METHOD_PERMISSION: Record<string, string> = {
  close: "core:window:allow-close",
  minimize: "core:window:allow-minimize",
  toggleMaximize: "core:window:allow-toggle-maximize",
  isMaximized: "core:window:allow-is-maximized",
  setDecorations: "core:window:allow-set-decorations",
  startDragging: "core:window:allow-start-dragging",
  setSkipTaskbar: "core:window:allow-set-skip-taskbar",
  onResized: "core:event:allow-listen",
  hide: "core:window:allow-hide",
  show: "core:window:allow-show",
  setFocus: "core:window:allow-set-focus",
  unminimize: "core:window:allow-unminimize",
};

/** Default permission sets, as listed in the ACL manifests. */
const DEFAULT_SETS: Record<string, string[]> = {
  "core:default": [
    "core:app:default",
    "core:event:default",
    "core:image:default",
    "core:menu:default",
    "core:path:default",
    "core:resources:default",
    "core:tray:default",
    "core:webview:default",
    "core:window:default",
  ],
  "core:app:default": [
    "core:app:allow-version",
    "core:app:allow-name",
    "core:app:allow-tauri-version",
    "core:app:allow-identifier",
    "core:app:allow-bundle-type",
    "core:app:allow-register-listener",
    "core:app:allow-remove-listener",
  ],
  "core:event:default": [
    "core:event:allow-listen",
    "core:event:allow-unlisten",
    "core:event:allow-emit",
    "core:event:allow-emit-to",
  ],
  "core:path:default": [
    "core:path:allow-resolve-directory",
    "core:path:allow-resolve",
    "core:path:allow-normalize",
    "core:path:allow-join",
    "core:path:allow-dirname",
    "core:path:allow-extname",
    "core:path:allow-basename",
    "core:path:allow-is-absolute",
  ],
  "core:window:default": [
    "core:window:allow-get-all-windows",
    "core:window:allow-scale-factor",
    "core:window:allow-inner-position",
    "core:window:allow-outer-position",
    "core:window:allow-inner-size",
    "core:window:allow-outer-size",
    "core:window:allow-is-fullscreen",
    "core:window:allow-is-minimized",
    "core:window:allow-is-maximized",
    "core:window:allow-is-focused",
    "core:window:allow-is-decorated",
    "core:window:allow-is-resizable",
    "core:window:allow-is-maximizable",
    "core:window:allow-is-minimizable",
    "core:window:allow-is-closable",
    "core:window:allow-is-visible",
    "core:window:allow-is-enabled",
    "core:window:allow-title",
    "core:window:allow-current-monitor",
    "core:window:allow-primary-monitor",
    "core:window:allow-monitor-from-point",
    "core:window:allow-available-monitors",
    "core:window:allow-cursor-position",
    "core:window:allow-theme",
    "core:window:allow-is-always-on-top",
    "core:window:allow-internal-toggle-maximize",
  ],
  "process:default": ["process:allow-exit", "process:allow-restart"],
  "dialog:default": [
    "dialog:allow-ask",
    "dialog:allow-confirm",
    "dialog:allow-message",
    "dialog:allow-save",
    "dialog:allow-open",
  ],
  "updater:default": [
    "updater:allow-check",
    "updater:allow-download",
    "updater:allow-install",
    "updater:allow-download-and-install",
  ],
  "opener:default": [
    "opener:allow-open-url",
    "opener:allow-reveal-item-in-dir",
    "opener:allow-default-urls",
  ],
};

function expandGranted(permissions: string[]): Set<string> {
  const granted = new Set<string>();
  const queue = [...permissions];
  while (queue.length) {
    const p = queue.shift()!;
    if (granted.has(p)) continue;
    granted.add(p);
    queue.push(...(DEFAULT_SETS[p] ?? []));
  }
  return granted;
}

interface ApiUse {
  module: string;
  name: string;
  file: string;
}

const STATIC_IMPORT_RE =
  /import\s+(?:type\s+)?\{([^}]*)\}\s+from\s+["'](@tauri-apps\/[\w/-]+)["']/g;
const DYNAMIC_IMPORT_RE =
  /(?:const|let|var)\s+\{([^}]*)\}\s*=\s*await\s+import\(\s*["'](@tauri-apps\/[\w/-]+)["']\s*\)/g;

function collectApiUses(source: string, file: string): ApiUse[] {
  const uses: ApiUse[] = [];
  for (const re of [STATIC_IMPORT_RE, DYNAMIC_IMPORT_RE]) {
    for (const m of source.matchAll(re)) {
      for (const raw of m[1].split(",")) {
        const name = raw
          .trim()
          .replace(/^type\s+/, "")
          .split(/\s+as\s+|\s*:\s*/)[0]
          .trim();
        if (name) uses.push({ module: m[2], name, file });
      }
    }
  }
  return uses;
}

function collectWindowMethodUses(source: string, file: string): ApiUse[] {
  if (!/from\s+["']@tauri-apps\/api\/window["']/.test(source)) return [];
  const uses: ApiUse[] = [];
  for (const m of source.matchAll(/\.(\w+)\(/g)) {
    if (m[1] in WINDOW_METHOD_PERMISSION) {
      uses.push({ module: "window", name: m[1], file });
    }
  }
  return uses;
}

function requiredPermissionFor(use: ApiUse): string | null | undefined {
  if (use.module === "window") return WINDOW_METHOD_PERMISSION[use.name];
  return REQUIRED_PERMISSION[use.module]?.[use.name];
}

function listSourceFiles(dir: string, out: string[] = []): string[] {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) listSourceFiles(full, out);
    else if (/\.(ts|tsx)$/.test(entry.name)) out.push(full);
  }
  return out;
}

const capability = JSON.parse(fs.readFileSync(CAPABILITY_FILE, "utf8")) as {
  permissions: Array<string | { identifier: string }>;
};
const grantedList = capability.permissions.map((p) =>
  typeof p === "string" ? p : p.identifier,
);
const granted = expandGranted(grantedList);

const uses = listSourceFiles(SRC_DIR).flatMap((file) => {
  const source = fs.readFileSync(file, "utf8");
  const rel = path.relative(ROOT, file).split(path.sep).join("/");
  return [
    ...collectApiUses(source, rel),
    ...collectWindowMethodUses(source, rel),
  ];
});

describe("Tauri capability contract", () => {
  it("finds Tauri API usages in src (sanity)", () => {
    expect(uses.some((u) => u.module === "@tauri-apps/plugin-process")).toBe(
      true,
    );
  });

  it("every Tauri API used by the frontend has a known permission mapping", () => {
    const unknown = uses
      .filter((u) => requiredPermissionFor(u) === undefined)
      .map((u) => `${u.module}#${u.name} (${u.file})`);
    expect(unknown).toEqual([]);
  });

  it("capabilities/default.json grants every permission the frontend needs", () => {
    const missing = uses
      .map((u) => ({ u, perm: requiredPermissionFor(u) }))
      .filter(({ perm }) => perm && !granted.has(perm))
      .map(({ u, perm }) => `${perm} for ${u.module}#${u.name} (${u.file})`);
    expect([...new Set(missing)]).toEqual([]);
  });

  it("grants process:allow-exit for the database-upgrade Quit button", () => {
    expect(granted.has("process:allow-exit")).toBe(true);
  });

  it("does not grant the unused process:allow-restart (restarts go through the restart_app command)", () => {
    const usesRelaunch = uses.some(
      (u) => u.module === "@tauri-apps/plugin-process" && u.name === "relaunch",
    );
    if (!usesRelaunch) {
      expect(grantedList).not.toContain("process:allow-restart");
    }
  });

  it.skipIf(!fs.existsSync(ACL_MANIFEST_FILE))(
    "default permission sets match the generated ACL manifest",
    () => {
      const manifest = JSON.parse(
        fs.readFileSync(ACL_MANIFEST_FILE, "utf8"),
      ) as Record<
        string,
        { default_permission?: { permissions: string[] } | null }
      >;
      for (const [setName, members] of Object.entries(DEFAULT_SETS)) {
        const plugin = setName.replace(/:default$/, "");
        const actual = manifest[plugin]?.default_permission?.permissions ?? [];
        const qualified = actual.map((p) =>
          p.includes(":") ? p : `${plugin}:${p}`,
        );
        expect([...members].sort(), setName).toEqual([...qualified].sort());
      }
    },
  );

  it("checker flags an API whose permission is not granted (self-test)", () => {
    const fakeUses = collectApiUses(
      'import { exit } from "@tauri-apps/plugin-process";\nconst { check } = await import("@tauri-apps/plugin-updater");',
      "x.ts",
    );
    expect(fakeUses.map((u) => u.name)).toEqual(["exit", "check"]);
    const onlyRestart = expandGranted(["process:allow-restart"]);
    expect(onlyRestart.has(requiredPermissionFor(fakeUses[0])!)).toBe(false);
    expect(
      expandGranted(["process:default"]).has(
        requiredPermissionFor(fakeUses[0])!,
      ),
    ).toBe(true);
  });
});
