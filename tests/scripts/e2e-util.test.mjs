// CCS-1407 / CCS-1408: helpers of the tauri-driver suites. The suites run
// only in CI (e2e.yml); these tests cover their pure parts locally.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  byText,
  cardButton,
  claudeProvider,
  isolatedEnv,
  lit,
  loadEnglish,
  parseReadyMarker,
  poll,
  slug,
  summarizeAxe,
  tamperBundle,
  translator,
  writeClaudeSession,
} from "../../e2e/lib/util.mjs";

const root = path.resolve(__dirname, "../..");

describe("XPath builders", () => {
  it("quotes text with and without apostrophes", () => {
    expect(lit("Add")).toBe("'Add'");
    expect(lit("Don't")).toBe(`concat('Don',"'",'t')`);
    expect(byText("button", "Save")).toBe(
      "//button[normalize-space(.)='Save']",
    );
    expect(cardButton("DeepSeek", "Edit")).toContain(
      "[not(.//*[contains(normalize-space(.), 'DeepSeek')",
    );
  });
});

describe("poll", () => {
  it("returns the first truthy value", async () => {
    let n = 0;
    await expect(
      poll("three", () => (++n >= 3 ? n : null), { interval: 1 }),
    ).resolves.toBe(3);
  });

  it("times out with the last error and a page description", async () => {
    await expect(
      poll(
        "never",
        () => {
          throw new Error("not yet");
        },
        { timeout: 20, interval: 5, describe: () => "<dom dump>" },
      ),
    ).rejects.toThrow(/waiting for never: not yet\n--- page ---\n<dom dump>/);
  });
});

describe("isolated environment", () => {
  it("points every home variable into the group's home and drops provider variables", () => {
    const env = isolatedEnv("/tmp/e2e-home", {
      PATH: "/bin",
      ANTHROPIC_API_KEY: "secret",
      OPENAI_BASE_URL: "x",
      gemini_api_key: "y",
    });
    expect(env.PATH).toBe("/bin");
    for (const key of ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"]) {
      expect(env[key]).toBe("/tmp/e2e-home");
    }
    expect(env.XDG_CONFIG_HOME).toBe(path.join("/tmp/e2e-home", ".config"));
    expect(env.ANTHROPIC_API_KEY).toBeUndefined();
    expect(env.OPENAI_BASE_URL).toBeUndefined();
    expect(env.gemini_api_key).toBeUndefined();
    expect(env.LANGUAGE).toBe("en");
  });

  it("slugs group and step names for artifact files", () => {
    expect(slug("Proxy, inbound keys & routing!")).toBe(
      "proxy-inbound-keys-routing",
    );
    expect(slug("")).toBe("unnamed");
  });
});

describe("English copy", () => {
  const t = translator(loadEnglish(root));

  it("includes lazily loaded feature locales and interpolates", () => {
    expect(t("healthDashboard.reset")).toBe("Reset breaker");
    expect(t("switchPreview.title", { name: "B" })).toBe("Preview switch to B");
    expect(t("palette.switchProvider", { name: "X" })).toBe("Switch to X");
  });

  it("throws on a missing key instead of matching undefined", () => {
    expect(() => t("no.such.key")).toThrow(/missing English copy/);
  });

  it("every key the suites use exists", () => {
    const keys = new Set();
    for (const file of fs.readdirSync(path.join(root, "e2e"))) {
      if (!file.endsWith(".mjs")) continue;
      const text = fs.readFileSync(path.join(root, "e2e", file), "utf8");
      for (const m of text.matchAll(/\bt\(\s*"([\w.]+)"/g)) keys.add(m[1]);
    }
    const lib = fs.readFileSync(path.join(root, "e2e/lib/app.mjs"), "utf8");
    for (const m of lib.matchAll(/\bt\(\s*"([\w.]+)"/g)) keys.add(m[1]);
    expect(keys.size).toBeGreaterThan(40);
    for (const key of keys) expect(() => t(key), key).not.toThrow();
  });
});

describe("readiness marker (CCS-1408)", () => {
  it("parses the first complete marker line", () => {
    const log = [
      "[INFO] starting",
      'CC_SWITCH_READY {"version":"3.9.0","pid":42,"startupMs":812,"window":"shown"}',
    ].join("\n");
    expect(parseReadyMarker(log)).toEqual({
      version: "3.9.0",
      pid: 42,
      startupMs: 812,
      window: "shown",
    });
    expect(parseReadyMarker('CC_SWITCH_READY {"vers')).toBeNull();
    expect(parseReadyMarker("nothing yet")).toBeNull();
  });

  it("the backend prints the same marker", () => {
    const rust = fs.readFileSync(
      path.join(root, "src-tauri/src/bootstrap.rs"),
      "utf8",
    );
    expect(rust).toContain('pub const READY_MARKER: &str = "CC_SWITCH_READY";');
    expect(
      fs.readFileSync(path.join(root, "src-tauri/src/lib.rs"), "utf8"),
    ).toContain("bootstrap::announce_ready(started);");
  });
});

describe("axe summaries", () => {
  it("keeps serious and critical violations, worst first", () => {
    const summary = summarizeAxe({
      violations: [
        { id: "region", impact: "moderate", help: "h", nodes: [] },
        {
          id: "color-contrast",
          impact: "serious",
          help: "contrast",
          nodes: [{ target: ["#a"] }, { target: ["iframe", "#b"] }],
        },
        { id: "aria-roles", impact: "critical", help: "roles", nodes: [] },
      ],
    });
    expect(summary.map((v) => v.id)).toEqual(["aria-roles", "color-contrast"]);
    expect(summary[1].targets).toEqual(["#a", "iframe #b"]);
    expect(summarizeAxe(undefined)).toEqual([]);
  });
});

describe("fixtures", () => {
  it("writes a Claude transcript where the session manager scans", () => {
    const home = fs.mkdtempSync(path.join(os.tmpdir(), "e2e-util-"));
    try {
      const file = writeClaudeSession(home, {
        id: "s-1",
        project: "work/demo",
        prompt: "hello",
      });
      expect(file).toBe(
        path.join(home, ".claude", "projects", "-work-demo", "s-1.jsonl"),
      );
      const lines = fs.readFileSync(file, "utf8").trim().split("\n");
      expect(JSON.parse(lines[0])).toMatchObject({
        type: "user",
        sessionId: "s-1",
        message: { content: "hello" },
      });
    } finally {
      fs.rmSync(home, { recursive: true, force: true });
    }
  });

  it("tampers with the signed payload only", () => {
    const signed = JSON.stringify({
      format: "cc-switch-team-bundle",
      payload: JSON.stringify({ name: "Team" }),
      publicKey: "pk",
      signature: "sig",
    });
    const tampered = JSON.parse(tamperBundle(signed));
    expect(tampered.signature).toBe("sig");
    expect(JSON.parse(tampered.payload).name).toBe("Team (edited)");
  });

  it("builds a Claude provider pointing at an upstream", () => {
    expect(claudeProvider("a", "A", "http://u").settingsConfig.env).toEqual({
      ANTHROPIC_BASE_URL: "http://u",
      ANTHROPIC_AUTH_TOKEN: "sk-e2e-a",
    });
  });
});

describe("suite layout (CCS-1408)", () => {
  it("every group gets its own app session and the files run one at a time", () => {
    const pkg = JSON.parse(
      fs.readFileSync(path.join(root, "package.json"), "utf8"),
    );
    expect(pkg.scripts["test:e2e"]).toContain("--test-concurrency=1");
    expect(pkg.scripts["test:e2e"]).toContain("e2e/*.test.mjs");
    const suites = fs
      .readdirSync(path.join(root, "e2e"))
      .filter((f) => f.endsWith(".test.mjs"));
    expect(suites.length).toBeGreaterThanOrEqual(5);
    let steps = 0;
    for (const file of suites) {
      const text = fs.readFileSync(path.join(root, "e2e", file), "utf8");
      expect(text, file).toContain("appGroup(");
      // Condition waits only: no fixed sleeps in the suites.
      expect(text, file).not.toMatch(/setTimeout\(r, \d+\)/);
      steps += (text.match(/\bstep\(/g) ?? []).length;
    }
    // 11 smoke steps + at least 10 phase-2/3 scenarios (CCS-1407).
    expect(steps).toBeGreaterThanOrEqual(21);
  });

  it("all suites parse", () => {
    for (const file of fs.readdirSync(path.join(root, "e2e"))) {
      if (!file.endsWith(".mjs")) continue;
      execFileSync(process.execPath, ["--check", path.join(root, "e2e", file)]);
    }
  });
});
