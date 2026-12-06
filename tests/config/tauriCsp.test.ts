import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  SRC_DIR,
  listSourceFiles,
  readRepoJson,
  relativeToSrc,
} from "./sourceFiles";

/**
 * Every source the webview may contact directly (`connect-src`). Each entry is
 * documented; add a host here only together with the code that needs it.
 *
 * - `'self'`: the app's own origin.
 * - `ipc:` / `http://ipc.localhost`: Tauri IPC (custom protocol on macOS/Linux,
 *   http fallback on Windows). All backend calls, including the updater, go
 *   through IPC.
 * - `https://models.dev`: `ModelsDevPickerDialog` fetches the public model
 *   catalog from `https://models.dev/api.json`.
 */
const ALLOWED_CONNECT_SOURCES = [
  "'self'",
  "ipc:",
  "http://ipc.localhost",
  "https://models.dev",
];

/**
 * Frontend files allowed to issue direct network requests (fetch, EventSource,
 * WebSocket, XMLHttpRequest, sendBeacon), keyed by path under `src/`, with the
 * origins they contact. The CSP is only enforced in packaged builds, so a new
 * direct request that is not listed here would fail only in release.
 */
const DIRECT_NETWORK_CALLERS: Record<string, string[]> = {
  "components/usage/ModelsDevPickerDialog.tsx": ["https://models.dev"],
};

const NETWORK_API_PATTERN =
  /(?<![\w$])fetch\s*\(|\bEventSource\b|\bWebSocket\b|\bXMLHttpRequest\b|\bsendBeacon\b/;

interface TauriConf {
  app: { security: { csp: string } };
}

interface Capability {
  permissions: Array<string | { identifier: string }>;
}

function parseCsp(csp: string): Map<string, string[]> {
  const directives = new Map<string, string[]>();
  for (const part of csp.split(";")) {
    const [name, ...sources] = part.trim().split(/\s+/);
    if (name) directives.set(name, sources);
  }
  return directives;
}

const conf = readRepoJson<TauriConf>("src-tauri", "tauri.conf.json");
const connectSrc = parseCsp(conf.app.security.csp).get("connect-src") ?? [];

describe("Tauri CSP", () => {
  it("connect-src has no scheme-wide sources", () => {
    expect(connectSrc.length).toBeGreaterThan(0);
    for (const source of connectSrc) {
      // A bare scheme ("https:", "http:", "ws:", ...) allows every host. Only
      // the Tauri IPC scheme is acceptable as a scheme source.
      if (/^[a-z][a-z0-9+.-]*:$/i.test(source)) {
        expect(source).toBe("ipc:");
      }
      expect(source).not.toContain("*");
    }
    expect(connectSrc).not.toContain("https:");
    expect(connectSrc).not.toContain("http:");
  });

  it("connect-src allows IPC and models.dev", () => {
    expect([...connectSrc].sort()).toEqual([...ALLOWED_CONNECT_SOURCES].sort());
  });

  it("only documented files make direct network requests, to allowed hosts", () => {
    const callers = listSourceFiles()
      .filter((file) => NETWORK_API_PATTERN.test(fs.readFileSync(file, "utf8")))
      .map(relativeToSrc);

    expect(callers).toEqual(Object.keys(DIRECT_NETWORK_CALLERS).sort());

    for (const [file, origins] of Object.entries(DIRECT_NETWORK_CALLERS)) {
      const source = fs.readFileSync(path.join(SRC_DIR, file), "utf8");
      for (const origin of origins) {
        expect(connectSrc).toContain(origin);
        expect(source).toContain(origin);
      }
    }
  });
});

describe("Tauri default capability", () => {
  it("capability does not grant set-skip-taskbar", () => {
    const capability = readRepoJson<Capability>(
      "src-tauri",
      "capabilities",
      "default.json",
    );
    const identifiers = capability.permissions.map((permission) =>
      typeof permission === "string" ? permission : permission.identifier,
    );
    expect(identifiers).not.toContain("core:window:allow-set-skip-taskbar");
  });
});
