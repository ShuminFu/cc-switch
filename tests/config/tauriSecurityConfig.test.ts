import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * SEC-13: the webview's Content-Security-Policy and the default capability
 * are pinned. Widening either (a new origin, a scheme wildcard, a new plugin
 * permission) has to change this test, i.e. be a reviewed decision.
 */
const conf = JSON.parse(
  fs.readFileSync(path.resolve("src-tauri/tauri.conf.json"), "utf8"),
);
const capability = JSON.parse(
  fs.readFileSync(path.resolve("src-tauri/capabilities/default.json"), "utf8"),
);

function directives(csp: string): Record<string, string[]> {
  return Object.fromEntries(
    csp
      .split(";")
      .map((d) => d.trim().split(/\s+/))
      .filter((parts) => parts[0])
      .map(([name, ...values]) => [name, values]),
  );
}

describe("SEC-13: Content-Security-Policy", () => {
  const csp = directives(conf.app.security.csp);

  it("is exactly the pinned policy", () => {
    expect(csp).toEqual({
      "default-src": ["'self'"],
      "script-src": ["'self'"],
      "style-src": ["'self'", "'unsafe-inline'"],
      // bundled icons are files or data: URIs; Copilot account avatars
      "img-src": ["'self'", "data:", "https://avatars.githubusercontent.com"],
      "font-src": ["'self'", "data:"],
      // Tauri IPC (ipc: on macOS/Linux, http://ipc.localhost on Windows) and
      // the one renderer fetch: the models.dev catalogue
      "connect-src": [
        "'self'",
        "ipc:",
        "http://ipc.localhost",
        "https://models.dev",
      ],
      "object-src": ["'none'"],
      "base-uri": ["'none'"],
      "form-action": ["'none'"],
      "frame-ancestors": ["'none'"],
    });
  });

  it("has no scheme wildcards", () => {
    for (const [name, values] of Object.entries(csp)) {
      for (const v of values) {
        expect(
          ["http:", "https:", "*", "ws:", "wss:"],
          `${name} ${v}`,
        ).not.toContain(v);
      }
    }
  });

  it("allows the origin the models.dev picker fetches from", () => {
    const picker = fs.readFileSync(
      path.resolve("src/components/usage/ModelsDevPickerDialog.tsx"),
      "utf8",
    );
    const urls = [...picker.matchAll(/"(https:\/\/[^"/]+)\//g)].map((m) => m[1]);
    expect(urls).toEqual(["https://models.dev"]);
    expect(csp["connect-src"]).toContain(urls[0]);
  });

  it("no renderer code fetches any other absolute URL", () => {
    const offenders: string[] = [];
    const walk = (dir: string) => {
      for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
        const p = path.join(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (/\.(ts|tsx)$/.test(e.name) && !/\.test\./.test(e.name)) {
          const src = fs.readFileSync(p, "utf8");
          for (const m of src.matchAll(/\bfetch\(\s*["'`](https?:[^"'`]+)/g)) {
            offenders.push(`${p}: ${m[1]}`);
          }
          if (/new (WebSocket|EventSource)\(/.test(src)) {
            offenders.push(`${p}: WebSocket/EventSource`);
          }
        }
      }
    };
    walk(path.resolve("src"));
    expect(offenders).toEqual([]);
  });
});

describe("SEC-13: default capability", () => {
  it("grants exactly the pinned permissions to the main window", () => {
    expect(capability.windows).toEqual(["main"]);
    expect([...capability.permissions].sort()).toEqual(
      [
        "core:default",
        "core:window:allow-close",
        "core:window:allow-is-maximized",
        "core:window:allow-minimize",
        "core:window:allow-set-decorations",
        "core:window:allow-set-skip-taskbar",
        "core:window:allow-start-dragging",
        "core:window:allow-toggle-maximize",
        "dialog:default",
        "opener:default",
        "process:allow-restart",
        "updater:default",
      ].sort(),
    );
  });

  it("is the only capability file", () => {
    expect(fs.readdirSync(path.resolve("src-tauri/capabilities"))).toEqual([
      "default.json",
    ]);
  });

  it("keeps the asset protocol closed", () => {
    expect(conf.app.security.assetProtocol).toEqual({
      enable: true,
      scope: [],
    });
  });
});
