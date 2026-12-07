// @vitest-environment node
import fs from "node:fs";
import path from "node:path";
import { parse as parseToml } from "smol-toml";
import { describe, expect, it } from "vitest";
import { REPO_ROOT, readRepoJson } from "./sourceFiles";

/**
 * Static checks that keep build and release secrets out of places they could
 * leak from: the renderer bundle (Vite env prefixes), workflow script bodies
 * and logs, long-lived workflow tokens, and an unused Tauri asset protocol.
 * Files are read as text; nothing here imports the configs.
 */

const WORKFLOWS_DIR = path.join(REPO_ROOT, ".github", "workflows");

/** Variables the release workflow writes to $GITHUB_ENV before the renderer build. */
const RELEASE_SECRET_ENV_VARS = [
  "TAURI_SIGNING_PRIVATE_KEY",
  "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
];

/**
 * A `${{ secrets.* }}` expression may only be the whole value of a map entry
 * (an `env:` or `with:` input), never part of a script body, where it would be
 * pasted into the shell source before the step runs.
 */
const SECRET_MAP_ENTRY =
  /^\s*(-\s+)?[A-Za-z_][A-Za-z0-9_-]*:\s*["']?\$\{\{\s*secrets\.[A-Za-z0-9_]+\s*\}\}["']?\s*$/;

function readRepoText(...segments: string[]): string {
  return fs.readFileSync(path.join(REPO_ROOT, ...segments), "utf8");
}

function listWorkflowFiles(): string[] {
  return fs
    .readdirSync(WORKFLOWS_DIR)
    .filter((name) => /\.ya?ml$/.test(name))
    .sort();
}

/** Parses the string entries of `envPrefix: [...]` from vite.config.ts. */
function readViteEnvPrefixes(): string[] {
  const source = readRepoText("vite.config.ts");
  const match = /\benvPrefix\s*:\s*(\[[^\]]*\]|["'][^"']*["'])/.exec(source);
  if (!match) throw new Error("vite.config.ts: envPrefix not found");
  return [...match[1].matchAll(/["']([^"']*)["']/g)].map((m) => m[1]);
}

/**
 * Returns the entries of the first top-level (column 0) `permissions:` block of
 * a workflow, e.g. `{ contents: "read" }`. Comments and blank lines are
 * skipped; the block ends at the next top-level key.
 */
function readTopLevelPermissions(
  source: string,
): Record<string, string> | null {
  const lines = source.split(/\r?\n/);
  const start = lines.findIndex((line) => /^permissions\s*:/.test(line));
  if (start === -1) return null;

  const inline = /^permissions\s*:\s*(\S.*)$/.exec(lines[start]);
  if (inline && !inline[1].startsWith("#")) {
    // Scalar form (`permissions: read-all`) or flow map (`{ contents: read }`).
    const entries: Record<string, string> = {};
    for (const pair of inline[1].replace(/[{}]/g, "").split(",")) {
      const [key, value] = pair.split(":").map((part) => part.trim());
      if (key && value) entries[key] = value;
      else if (key) entries["*"] = key;
    }
    return entries;
  }

  const entries: Record<string, string> = {};
  for (const line of lines.slice(start + 1)) {
    if (/^\s*(#.*)?$/.test(line)) continue;
    if (!/^\s/.test(line)) break;
    const entry = /^\s+([A-Za-z-]+)\s*:\s*([A-Za-z-]+)\s*(#.*)?$/.exec(line);
    if (entry) entries[entry[1]] = entry[2];
  }
  return entries;
}

/**
 * Returns the text of each step that uses `actions/checkout`, from its `uses:`
 * line up to the next step or job (the next line indented at most as far as
 * the step's leading `- `).
 */
function readCheckoutSteps(source: string): string[] {
  const lines = source.split(/\r?\n/);
  const steps: string[] = [];
  lines.forEach((line, index) => {
    if (!/^\s*(-\s+)?uses:\s*actions\/checkout@/.test(line)) return;
    // Find the line that opens this step ("- name:" or "- uses:").
    let open = index;
    while (open > 0 && !/^\s*-\s/.test(lines[open])) open -= 1;
    const stepIndent = /^(\s*)-/.exec(lines[open])?.[1].length ?? 0;
    const body = [lines[open]];
    for (const next of lines.slice(open + 1)) {
      if (!/^\s*(#.*)?$/.test(next)) {
        const indent = /^(\s*)/.exec(next)?.[1].length ?? 0;
        if (indent <= stepIndent) break;
      }
      body.push(next);
    }
    steps.push(body.join("\n"));
  });
  return steps;
}

describe("Vite env exposure", () => {
  const prefixes = readViteEnvPrefixes();

  it("envPrefix has no bare TAURI_ entry", () => {
    expect(prefixes.length).toBeGreaterThan(0);
    expect(prefixes).not.toContain("TAURI_");
    expect(prefixes).toContain("TAURI_ENV_");
  });

  it("no envPrefix entry exposes the updater signing key variables", () => {
    for (const prefix of prefixes) {
      expect(prefix).not.toBe("");
      for (const name of RELEASE_SECRET_ENV_VARS) {
        expect(name.startsWith(prefix), `${prefix} exposes ${name}`).toBe(
          false,
        );
      }
    }
  });
});

describe("workflow secrets", () => {
  it("secrets are only referenced as whole env:/with: map values", () => {
    const offenders: string[] = [];
    for (const file of listWorkflowFiles()) {
      readRepoText(".github", "workflows", file)
        .split(/\r?\n/)
        .forEach((line, index) => {
          if (line.includes("${{ secrets.") && !SECRET_MAP_ENTRY.test(line)) {
            offenders.push(`.github/workflows/${file}:${index + 1}: ${line}`);
          }
        });
    }
    expect(offenders).toEqual([]);
  });

  it("release.yml masks the derived signing key and never prints a key prefix", () => {
    const release = readRepoText(".github", "workflows", "release.yml");
    expect(release).toContain('echo "::add-mask::$KEY_B64"');
    expect(release).toContain('echo "::add-mask::$TAURI_KEY_PASSWORD"');
    expect(release).not.toMatch(/\bhead\s+-c\b/);
  });
});

describe("workflow token permissions", () => {
  for (const file of ["ci.yml", "release.yml"]) {
    it(`${file} defaults to a read-only contents token`, () => {
      const permissions = readTopLevelPermissions(
        readRepoText(".github", "workflows", file),
      );
      expect(permissions).toEqual({ contents: "read" });
    });

    it(`${file} does not persist the token in .git/config`, () => {
      const steps = readCheckoutSteps(
        readRepoText(".github", "workflows", file),
      );
      expect(steps.length).toBeGreaterThan(0);
      for (const step of steps) {
        expect(step).toMatch(/^\s+persist-credentials:\s*false\s*$/m);
      }
    });
  }

  it("only the publishing jobs of release.yml request contents: write", () => {
    const lines = readRepoText(".github", "workflows", "release.yml").split(
      /\r?\n/,
    );
    const writers: string[] = [];
    let job = "";
    for (const line of lines) {
      const jobHeader = /^ {2}([A-Za-z0-9_-]+):\s*$/.exec(line);
      if (jobHeader) job = jobHeader[1];
      if (/^\s+contents:\s*write\b/.test(line)) writers.push(job);
    }
    expect(writers.sort()).toEqual(["assemble-latest-json", "publish-release"]);
  });
});

describe("Tauri asset protocol", () => {
  interface TauriConfig {
    app?: { security?: { assetProtocol?: { enable?: boolean } } };
  }

  it("no Tauri config enables the asset protocol", () => {
    const configs = fs
      .readdirSync(path.join(REPO_ROOT, "src-tauri"))
      .filter((name) => /^tauri(\.[a-z]+)?\.conf\.json$/.test(name));
    expect(configs).toContain("tauri.conf.json");
    for (const name of configs) {
      const config = readRepoJson<TauriConfig>("src-tauri", name);
      expect(config.app?.security?.assetProtocol?.enable ?? false).toBe(false);
    }
  });

  it("the tauri crate is built without the protocol-asset feature", () => {
    const manifest = parseToml(readRepoText("src-tauri", "Cargo.toml")) as {
      dependencies?: Record<string, string | { features?: string[] }>;
    };
    const tauri = manifest.dependencies?.tauri;
    expect(tauri).toBeDefined();
    const features = typeof tauri === "object" ? (tauri.features ?? []) : [];
    expect(features).not.toContain("protocol-asset");
  });
});
