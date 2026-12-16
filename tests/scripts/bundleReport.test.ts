import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import {
  BUDGETS,
  ENTRY_BASELINE_GZIP_KIB,
  ENTRY_TOLERANCE,
  collect,
  evaluate,
  type BundleAsset,
} from "../../scripts/bundle-report.mjs";

// CCS-094: startup bundle budget and lazy-chunk checks.
const KIB = 1024;
const lazyLocales: BundleAsset[] = [
  "ja-AbCd1234",
  "zh-Ef_g5678",
  "zh-TW-Hi-j9012",
].map((name) => ({
  file: `assets/${name}.js`,
  type: "js",
  bytes: 10 * KIB,
  gzipBytes: 4 * KIB,
  entry: false,
}));
const entry = (gzipKiB: number, forbidden: string[] = []): BundleAsset => ({
  file: "assets/index-Abc12345.js",
  type: "js",
  bytes: gzipKiB * 3 * KIB,
  gzipBytes: gzipKiB * KIB,
  entry: true,
  forbidden,
});

describe("bundle budget (CCS-094)", () => {
  it("allows at most 5% over the checked-in entry baseline", () => {
    expect(ENTRY_TOLERANCE).toBe(0.05);
    expect(BUDGETS.entryJsGzipKiB).toBe(
      Math.round(ENTRY_BASELINE_GZIP_KIB * 1.05),
    );
    const within = evaluate([
      entry(ENTRY_BASELINE_GZIP_KIB * 1.04),
      ...lazyLocales,
    ]);
    expect(within.failures).toEqual([]);
    const over = evaluate([
      entry(ENTRY_BASELINE_GZIP_KIB * 1.06),
      ...lazyLocales,
    ]);
    expect(over.failures).toEqual([
      expect.stringMatching(/^entry JS .* > \d+ KiB$/),
    ]);
  });

  it("fails when deep-link, onboarding or cmdk code is in the entry chunk", () => {
    const result = evaluate([entry(100, ["cmdk"]), ...lazyLocales]);
    expect(result.failures).toEqual([
      "entry chunk assets/index-Abc12345.js contains cmdk code",
    ]);
  });

  it("requires separate lazy chunks for ja, zh and zh-TW", () => {
    const result = evaluate([entry(100), lazyLocales[0]]);
    expect(result.failures).toEqual([
      "no separate lazy chunk for the zh locale",
      "no separate lazy chunk for the zh-TW locale",
    ]);
    // A locale bundled into the entry does not count.
    const bundled = evaluate([
      entry(100),
      ...lazyLocales.map((a) => ({ ...a, entry: true })),
    ]);
    expect(bundled.failures).toHaveLength(3);
  });

  describe("collect", () => {
    const dist = fs.mkdtempSync(path.join(os.tmpdir(), "bundle-report-"));
    afterAll(() => fs.rmSync(dist, { recursive: true, force: true }));

    it("marks entry assets and finds forbidden markers only in them", () => {
      fs.mkdirSync(path.join(dist, "assets"));
      fs.writeFileSync(
        path.join(dist, "index.html"),
        '<script type="module" src="./assets/index-Abc12345.js"></script>',
      );
      fs.writeFileSync(
        path.join(dist, "assets/index-Abc12345.js"),
        'const a="deeplink-queue-notice";',
      );
      fs.writeFileSync(
        path.join(dist, "assets/command-Xyz12345.js"),
        'const b="cmdk-input";',
      );
      const assets = collect(dist);
      const byFile = Object.fromEntries(assets.map((a) => [a.file, a]));
      expect(byFile["assets/index-Abc12345.js"].entry).toBe(true);
      expect(byFile["assets/index-Abc12345.js"].forbidden).toEqual([
        "deep-link review dialog",
      ]);
      expect(byFile["assets/command-Xyz12345.js"].entry).toBe(false);
      expect(byFile["assets/command-Xyz12345.js"].forbidden).toEqual([]);
    });
  });
});
