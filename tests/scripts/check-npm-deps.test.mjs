// CCS-922: npm advisories and licenses gate CI.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  auditProblems,
  denyTomlAllowList,
  licenseAllowed,
  licenseProblems,
  reviewDateProblems,
} from "../../scripts/check-npm-deps.mjs";

const root = path.resolve(__dirname, "../..");
const script = path.join(root, "scripts/check-npm-deps.mjs");
const allowed = denyTomlAllowList(
  fs.readFileSync(path.join(root, "src-tauri/deny.toml"), "utf8"),
);

describe("licenses", () => {
  it("uses deny.toml's allow list", () => {
    expect(allowed).toContain("MIT");
    expect(allowed).toContain("Apache-2.0 WITH LLVM-exception");
    expect(allowed).not.toContain("GPL-3.0");
  });

  it("evaluates SPDX OR / AND / WITH", () => {
    expect(licenseAllowed("MIT OR Apache-2.0", allowed)).toBe(true);
    expect(licenseAllowed("(MIT OR GPL-3.0-only)", allowed)).toBe(true);
    expect(licenseAllowed("MIT AND ISC", allowed)).toBe(true);
    expect(licenseAllowed("MIT AND GPL-3.0-only", allowed)).toBe(false);
    expect(licenseAllowed("Apache-2.0 WITH LLVM-exception", allowed)).toBe(
      true,
    );
    expect(licenseAllowed("UNKNOWN", allowed)).toBe(false);
    expect(licenseAllowed("MIT OR", allowed)).toBe(false);
  });

  it("adding a GPL npm dependency fails the check", () => {
    const report = {
      MIT: [{ name: "react", versions: ["18.3.1"] }],
      "GPL-3.0-only": [{ name: "some-gpl-lib", versions: ["1.0.0"] }],
    };
    expect(licenseProblems(report, allowed)).toEqual([
      'some-gpl-lib@1.0.0: license "GPL-3.0-only" is not in deny.toml\'s allow list',
    ]);
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "npm-licenses-"));
    const input = path.join(dir, "licenses.json");
    fs.writeFileSync(input, JSON.stringify(report));
    const r = spawnSync(
      process.execPath,
      [script, "licenses", "--input", input],
      {
        encoding: "utf8",
      },
    );
    expect(r.status).not.toBe(0);
    expect(r.stderr).toContain("some-gpl-lib");
    fs.rmSync(dir, { recursive: true, force: true });
  });
});

describe("audit", () => {
  const today = new Date("2026-12-01T00:00:00Z");
  const report = {
    advisories: {
      1: {
        id: 1,
        github_advisory_id: "GHSA-aaaa-bbbb-cccc",
        module_name: "zod",
        severity: "high",
        title: "Memory exhaustion",
        patched_versions: ">=4.6.6",
      },
      2: {
        id: 2,
        github_advisory_id: "GHSA-dddd-eeee-ffff",
        module_name: "i18next",
        severity: "moderate",
        title: "Prototype issue",
        patched_versions: ">=26.3.4",
      },
    },
  };

  it("fails on high advisories and ignores moderate ones", () => {
    expect(auditProblems(report, [], today)).toEqual([
      'zod: high GHSA-aaaa-bbbb-cccc "Memory exhaustion" (fixed in >=4.6.6)',
    ]);
  });

  it("accepts an allowlisted advisory until it expires", () => {
    const entry = {
      id: "GHSA-aaaa-bbbb-cccc",
      reason: "local input only",
      expires: "2027-01-31",
    };
    expect(auditProblems(report, [entry], today)).toEqual([]);
    expect(
      auditProblems(report, [entry], new Date("2027-02-01T00:00:00Z")),
    ).toEqual([
      "allowlist entry GHSA-aaaa-bbbb-cccc expired on 2027-01-31: upgrade or re-review it",
      'zod: high GHSA-aaaa-bbbb-cccc "Memory exhaustion" (fixed in >=4.6.6)',
    ]);
  });

  it("rejects allowlist entries without a reason or expiry", () => {
    expect(auditProblems({}, [{ id: "GHSA-x" }], today)).toHaveLength(1);
  });

  it("the committed allowlist is well-formed", () => {
    const list = JSON.parse(
      fs.readFileSync(
        path.join(root, ".github/npm-audit-allowlist.json"),
        "utf8",
      ),
    );
    expect(auditProblems({}, list, new Date("2026-12-01T00:00:00Z"))).toEqual(
      [],
    );
  });
});

describe("deny.toml review dates", () => {
  it("requires a future review date on every ignore", () => {
    const toml = [
      "[advisories]",
      "ignore = [",
      '    { id = "RUSTSEC-1", reason = "x; review by 2027-03-01" },',
      '    { id = "RUSTSEC-2", reason = "no date" },',
      "]",
    ].join("\n");
    expect(reviewDateProblems(toml, new Date("2026-12-01T00:00:00Z"))).toEqual([
      'deny.toml: ignored RUSTSEC-2 has no "review by YYYY-MM-DD" in its reason',
    ]);
    expect(
      reviewDateProblems(toml, new Date("2027-04-01T00:00:00Z")),
    ).toHaveLength(2);
  });

  it("the committed deny.toml passes today", () => {
    const toml = fs.readFileSync(
      path.join(root, "src-tauri/deny.toml"),
      "utf8",
    );
    expect(reviewDateProblems(toml, new Date("2026-12-01T00:00:00Z"))).toEqual(
      [],
    );
  });
});
