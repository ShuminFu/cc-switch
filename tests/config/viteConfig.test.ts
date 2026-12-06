import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// Read as text: importing vite.config.ts would load code-inspector-plugin and
// other node-only code into the test environment.
const VITE_CONFIG = path.resolve(__dirname, "..", "..", "vite.config.ts");

// Written to $GITHUB_ENV by the release workflow before `vite build` runs.
const RELEASE_SECRETS = [
  "TAURI_SIGNING_PRIVATE_KEY",
  "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
];

function readEnvPrefixes(source: string): string[] {
  const match = source.match(/envPrefix:\s*\[([^\]]*)\]/);
  if (!match) {
    throw new Error("vite.config.ts: envPrefix array not found");
  }
  return match[1]
    .split(",")
    .map((entry) => entry.trim())
    .filter((entry) => entry.length > 0)
    .map((entry) => entry.replace(/^(["'`])(.*)\1$/, "$2"));
}

describe("vite.config.ts envPrefix", () => {
  const prefixes = readEnvPrefixes(fs.readFileSync(VITE_CONFIG, "utf8"));

  it("is a non-empty list without an empty prefix", () => {
    expect(prefixes.length).toBeGreaterThan(0);
    expect(prefixes).not.toContain("");
  });

  it.each(RELEASE_SECRETS)("never exposes %s to the client bundle", (name) => {
    expect(prefixes.filter((prefix) => name.startsWith(prefix))).toEqual([]);
  });
});
