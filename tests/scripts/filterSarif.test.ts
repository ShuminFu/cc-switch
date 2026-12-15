import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  cfgTestRanges,
  filterSarif,
  isTestPath,
} from "../../scripts/ci/filter-sarif.mjs";

const LIB = [
  "fn production() {", // 1
  "    let key = [0u8; 32];", // 2
  "}", // 3
  "", // 4
  "#[cfg(test)]", // 5
  "#[allow(clippy::unwrap_used)]", // 6
  "mod tests {", // 7
  "    use super::*;", // 8
  '    const KEY: &str = "sk-test";', // 9
  "    mod nested {", // 10
  "    }", // 11
  "}", // 12
  "", // 13
  "fn after_tests() {}", // 14
  "", // 15
  "#[cfg(test)]", // 16
  "mod sibling;", // 17
].join("\n");

interface Result {
  ruleId: string;
  locations?: Array<{
    physicalLocation: {
      artifactLocation: { uri: string };
      region: { startLine: number };
    };
  }>;
}

function result(uri: string, line: number): Result {
  return {
    ruleId: "rust/hard-coded-cryptographic-value",
    locations: [
      {
        physicalLocation: {
          artifactLocation: { uri },
          region: { startLine: line },
        },
      },
    ],
  };
}

describe("scripts/ci/filter-sarif.mjs", () => {
  it("finds rustfmt-shaped inline cfg(test) modules", () => {
    expect(cfgTestRanges(LIB)).toEqual([[5, 12]]);
    // Unterminated block: nothing is treated as test code.
    expect(cfgTestRanges("#[cfg(test)]\nmod tests {\n    fn x() {}\n")).toEqual(
      [],
    );
  });

  it("recognises test-only Rust module files", () => {
    expect(isTestPath("src-tauri/src/database/tests.rs")).toBe(true);
    expect(isTestPath("src-tauri/src/services/proxy/tests/lifecycle.rs")).toBe(
      true,
    );
    expect(isTestPath("src-tauri/src/services/s3_sync_e2e_tests.rs")).toBe(
      true,
    );
    expect(isTestPath("src-tauri/src/test_support.rs")).toBe(true);
    expect(isTestPath("src-tauri/src/secrets/envelope.rs")).toBe(false);
    expect(isTestPath("src-tauri/src/lib.rs")).toBe(false);
  });

  it("drops only results whose primary location is test code", () => {
    const sarif: { runs: Array<{ results: Result[] }> } = {
      runs: [
        {
          results: [
            result("src-tauri/src/lib.rs", 2), // production: kept
            result("src-tauri/src/lib.rs", 9), // inline test module: dropped
            result("src-tauri/src/lib.rs", 14), // after the module: kept
            result("src-tauri/src/database/tests.rs", 3), // dropped
            result("src/components/Foo.tsx", 9), // not Rust: kept
            { ruleId: "no-location" }, // kept
          ],
        },
      ],
    };
    const { sarif: out, dropped } = filterSarif(sarif, (rel) =>
      rel === "src-tauri/src/lib.rs" ? LIB : null,
    );
    expect(dropped).toBe(2);
    const kept = out.runs[0].results.map((r) =>
      r.locations
        ? `${r.locations[0].physicalLocation.artifactLocation.uri}:${r.locations[0].physicalLocation.region.startLine}`
        : r.ruleId,
    );
    expect(kept).toEqual([
      "src-tauri/src/lib.rs:2",
      "src-tauri/src/lib.rs:14",
      "src/components/Foo.tsx:9",
      "no-location",
    ]);
  });
});

describe(".github/workflows/codeql.yml", () => {
  const read = (rel: string) =>
    fs.readFileSync(path.resolve(__dirname, "../..", rel), "utf8");
  const WORKFLOW = read(".github/workflows/codeql.yml");

  it("uses the config file and filters test code before a SHA-pinned upload", () => {
    expect(WORKFLOW).toContain(
      "config-file: ./.github/codeql/codeql-config.yml",
    );
    expect(WORKFLOW).toContain("upload: never");
    const analyze = WORKFLOW.indexOf("codeql-action/analyze@");
    const filter = WORKFLOW.indexOf("node scripts/ci/filter-sarif.mjs");
    const upload = WORKFLOW.indexOf("codeql-action/upload-sarif@");
    expect(analyze).toBeGreaterThan(0);
    expect(filter).toBeGreaterThan(analyze);
    expect(upload).toBeGreaterThan(filter);
    for (const m of WORKFLOW.matchAll(/uses: ([^\s]+)/g)) {
      expect(m[1], m[1]).toMatch(/@[0-9a-f]{40}$/);
    }
  });

  it("ignores test and generated paths", () => {
    const config = read(".github/codeql/codeql-config.yml");
    for (const p of ["tests/**", "src-tauri/tests/**", "docs/roadmap/**"]) {
      expect(config).toContain(`- ${p}`);
    }
  });
});
