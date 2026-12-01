import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { afterEach, describe, expect, it } from "vitest";
import {
  checkCatalog,
  restoreCache,
  tamperCache,
  validateCatalog,
} from "../../scripts/lib/catalog-check.mjs";
import { generateKeyPair, sign } from "../../scripts/lib/minisign.mjs";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";

const root = path.resolve(__dirname, "../..");
const fixtures = path.join(root, "src-tauri/src/services/catalog_fixtures");
const dirs: string[] = [];
const tmp = () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-catalog-"));
  dirs.push(d);
  return d;
};
afterEach(() => {
  for (const d of dirs.splice(0))
    fs.rmSync(d, { recursive: true, force: true });
});

const BUNDLED: Record<string, readonly { name: string }[]> = {
  claude: providerPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  opencode: opencodeProviderPresets,
  openclaw: openclawProviderPresets,
  hermes: hermesProviderPresets,
};

describe("CA-02 catalog check", () => {
  it("accepts the Rust fixture signed by tauri signer", () => {
    const result = checkCatalog({
      data: fs.readFileSync(path.join(fixtures, "fixture.json")),
      signature: fs.readFileSync(
        path.join(fixtures, "fixture.json.sig"),
        "utf8",
      ),
      pubkey: fs.readFileSync(path.join(fixtures, "test.key.pub"), "utf8"),
    });
    expect(result.problems).toEqual([]);
    expect(result.presetCount).toBeGreaterThan(0);
  });

  it("rejects what the app would reject: wrong key, tampering, old version, bad shape", () => {
    const key = generateKeyPair();
    const doc = {
      format: "cc-switch-catalog",
      version: 202612011200,
      generatedAt: "2026-12-01T12:00:00Z",
      presets: { claude: [{ name: "Vendor X", settingsConfig: { env: {} } }] },
      pricing: [],
    };
    const data = JSON.stringify(doc);
    const signature = sign(data, key);
    expect(
      checkCatalog({ data, signature, pubkey: key.publicKeyText }).ok,
    ).toBe(true);

    const other = generateKeyPair();
    expect(
      checkCatalog({ data, signature, pubkey: other.publicKeyText })
        .problems[0],
    ).toMatch(/^signature: signed with key/);

    const tampered = data.replace("Vendor X", "Vendor Y");
    expect(
      checkCatalog({ data: tampered, signature, pubkey: key.publicKeyText })
        .problems,
    ).toEqual(["signature: signature does not match the data"]);

    expect(
      checkCatalog({
        data,
        signature,
        pubkey: key.publicKeyText,
        bundledVersion: doc.version + 1,
      }).problems[0],
    ).toMatch(/older than the bundled/);

    expect(
      validateCatalog({
        format: "other",
        version: 1,
        presets: { claude: [{ name: "" }], codex: {} },
        plugins: [{ id: "p", name: "P", url: "http://x" }],
      }),
    ).toEqual([
      'unexpected format "other"',
      "presets.claude[0] needs a name and a settingsConfig object",
      "presets.codex must be a list",
      'plugins: entry "p" needs an id, a name and an https URL',
    ]);
  });

  it("tamper and restore the cached copy for the manual fallback check", () => {
    const dir = tmp();
    const original = fs.readFileSync(
      path.join(fixtures, "fixture.json"),
      "utf8",
    );
    fs.writeFileSync(path.join(dir, "catalog.json"), original);
    tamperCache(dir);
    expect(fs.readFileSync(path.join(dir, "catalog.json"), "utf8")).not.toBe(
      original,
    );
    restoreCache(dir);
    expect(fs.readFileSync(path.join(dir, "catalog.json"), "utf8")).toBe(
      original,
    );
    expect(() => restoreCache(dir)).toThrow(/no backup/);
  });
});

describe("CA-02 catalog/presets.json", () => {
  const raw = JSON.parse(
    fs.readFileSync(path.join(root, "catalog/presets.json"), "utf8"),
  ) as Record<string, unknown>;
  const apps = Object.keys(raw).filter((k) => !k.startsWith("_"));

  it("only lists apps that have bundled presets", () => {
    for (const app of apps) expect(Object.keys(BUNDLED)).toContain(app);
  });

  it("has valid, unique presets that do not shadow a bundled one", () => {
    expect(
      validateCatalog({
        format: "cc-switch-catalog",
        version: 0,
        presets: Object.fromEntries(apps.map((a) => [a, raw[a]])),
      }),
    ).toEqual([]);
    for (const app of apps) {
      const list = raw[app] as { name: string }[];
      const names = list.map((p) => p.name.toLowerCase());
      expect(new Set(names).size, `${app}: duplicate names`).toBe(names.length);
      // useCatalogPresets drops catalog presets whose name is already bundled,
      // so such an entry would never show up in the app.
      const bundled = new Set(BUNDLED[app].map((p) => p.name.toLowerCase()));
      for (const n of names) {
        expect(bundled.has(n), `${app}: "${n}" is already bundled`).toBe(false);
      }
    }
  });

  it("builds into a catalog the app accepts", () => {
    const dir = tmp();
    const models = path.join(dir, "models.json");
    fs.writeFileSync(models, "{}");
    const out = path.join(dir, "catalog.json");
    execFileSync(
      process.execPath,
      [path.join(root, "scripts/build-catalog.mjs"), "--out", out],
      { env: { ...process.env, MODELS_DEV_JSON: models }, stdio: "ignore" },
    );
    const doc = JSON.parse(fs.readFileSync(out, "utf8"));
    expect(validateCatalog(doc)).toEqual([]);
    const bundled = JSON.parse(
      fs.readFileSync(
        path.join(root, "src-tauri/src/resources/catalog.json"),
        "utf8",
      ),
    );
    expect(doc.version).toBeGreaterThanOrEqual(bundled.version);
  });
});
