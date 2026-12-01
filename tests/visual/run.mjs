#!/usr/bin/env node
// CA-10: visual snapshots and real-engine contrast checks for the Ladle
// stories (DX-03 follow-up).
//
// Serves the `pnpm ladle:build` output (dist-ladle/), opens every story in
// Chromium in the light and the dark theme, and
//   1. compares a screenshot with tests/visual/baselines/<story>--<theme>.png
//      (fails above MAX_DIFF_RATIO of differing pixels), and
//   2. runs axe-core with `color-contrast` enabled (jsdom cannot compute it;
//      see docs/dev/accessibility.md) and fails on any contrast violation and
//      any other serious / critical one.
//
// Usage (from the repo root, after `pnpm ladle:build`):
//   pnpm --dir tests/visual test            check
//   pnpm --dir tests/visual update          rewrite the baselines
// Diffs and the actual screenshots of failures land in tests/visual/artifacts/.
//
// Rendering is pinned so baselines are stable across machines: DejaVu fonts
// (fonts-dejavu-core), no animations, no caret, 1x scale, fixed viewport.
import {
  createReadStream,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import pixelmatch from "pixelmatch";
import { chromium } from "playwright";
import { PNG } from "pngjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const root = resolve(here, "../..");
const dist = resolve(process.env.LADLE_DIST ?? join(root, "dist-ladle"));
const baselines = join(here, "baselines");
const artifacts = join(here, "artifacts");
const update = process.argv.includes("--update");
const acceptContrast = process.argv.includes("--accept-known");
const only = process.argv.find((a) => a.startsWith("--story="))?.slice(8);
/**
 * Contrast debt that existed when the check was added (see
 * docs/dev/accessibility.md): `<story>--<theme> <rule> <target>` entries. A
 * violation not listed fails; a listed one that no longer occurs fails too, so
 * the list only shrinks. `--accept-known` rewrites it (do not use it to hide a
 * new violation).
 */
const knownFile = join(here, "known-violations.json");

/** Share of pixels that may differ (anti-aliasing noise), and the per-pixel colour tolerance. */
export const MAX_DIFF_RATIO = Number(
  process.env.VISUAL_MAX_DIFF_RATIO ?? 0.002,
);
const PIXEL_THRESHOLD = 0.1;
const THEMES = ["light", "dark"];
const VIEWPORT = { width: 1024, height: 768 };

const PINNED_CSS = `
  *, *::before, *::after {
    animation: none !important;
    transition: none !important;
    caret-color: transparent !important;
  }
  html, body, body * { font-family: "DejaVu Sans", sans-serif !important; }
  code, pre, kbd, samp, .font-mono, .font-mono * { font-family: "DejaVu Sans Mono", monospace !important; }
`;

const TYPES = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".woff2": "font/woff2",
};

function serve(dir) {
  const server = createServer((req, res) => {
    const path = decodeURIComponent(
      new URL(req.url ?? "/", "http://x").pathname,
    );
    let file = normalize(join(dir, path));
    if (!file.startsWith(dir) || !existsSync(file) || path.endsWith("/")) {
      file = join(dir, "index.html");
    }
    res.setHeader(
      "content-type",
      TYPES[extname(file)] ?? "application/octet-stream",
    );
    createReadStream(file).pipe(res);
  });
  return new Promise((done) => {
    server.listen(0, "127.0.0.1", () => done(server));
  });
}

/** Compare `actual` (PNG bytes) with the baseline; returns a failure message or null. */
function compare(name, actual) {
  const file = join(baselines, `${name}.png`);
  if (update) {
    writeFileSync(file, actual);
    return null;
  }
  if (!existsSync(file)) {
    writeFileSync(join(artifacts, `${name}.actual.png`), actual);
    return `${name}: no baseline (run \`pnpm --dir tests/visual update\` and commit tests/visual/baselines/)`;
  }
  const want = PNG.sync.read(readFileSync(file));
  const got = PNG.sync.read(actual);
  if (want.width !== got.width || want.height !== got.height) {
    writeFileSync(join(artifacts, `${name}.actual.png`), actual);
    return `${name}: size ${got.width}x${got.height}, baseline ${want.width}x${want.height}`;
  }
  const diff = new PNG({ width: want.width, height: want.height });
  const pixels = pixelmatch(
    want.data,
    got.data,
    diff.data,
    want.width,
    want.height,
    {
      threshold: PIXEL_THRESHOLD,
    },
  );
  const ratio = pixels / (want.width * want.height);
  if (ratio > MAX_DIFF_RATIO) {
    writeFileSync(join(artifacts, `${name}.actual.png`), actual);
    writeFileSync(join(artifacts, `${name}.diff.png`), PNG.sync.write(diff));
    return `${name}: ${(ratio * 100).toFixed(3)}% of pixels differ (max ${(MAX_DIFF_RATIO * 100).toFixed(3)}%)`;
  }
  return null;
}

/** axe-core in the page: contrast violations, plus any other serious / critical one. */
async function audit(page, axeSource) {
  await page.addScriptTag({ content: axeSource });
  const results = await page.evaluate(async () => {
    // eslint-disable-next-line no-undef
    const r = await window.axe.run(document, {
      runOnly: {
        type: "tag",
        values: ["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"],
      },
      rules: { "color-contrast": { enabled: true } },
      resultTypes: ["violations"],
    });
    return r.violations.map((v) => ({
      id: v.id,
      impact: v.impact,
      nodes: v.nodes.map((n) => ({
        target: n.target.join(" "),
        summary: n.failureSummary?.split("\n")[1]?.trim() ?? "",
      })),
    }));
  });
  return results.filter(
    (v) =>
      v.id === "color-contrast" ||
      v.impact === "serious" ||
      v.impact === "critical",
  );
}

async function main() {
  if (!existsSync(join(dist, "meta.json"))) {
    throw new Error(
      `${dist}/meta.json not found; run \`pnpm ladle:build\` first.`,
    );
  }
  const stories = Object.keys(
    JSON.parse(readFileSync(join(dist, "meta.json"), "utf8")).stories,
  )
    .filter((id) => !only || id === only)
    .sort();
  const axeSource = readFileSync(
    createRequire(import.meta.url).resolve("axe-core/axe.min.js"),
    "utf8",
  );
  rmSync(artifacts, { recursive: true, force: true });
  mkdirSync(artifacts, { recursive: true });
  mkdirSync(baselines, { recursive: true });

  const server = await serve(dist);
  const { port } = server.address();
  const browser = await chromium.launch();
  const failures = [];
  const violations = [];
  const seen = new Set();
  const known = new Set(
    existsSync(knownFile) ? JSON.parse(readFileSync(knownFile, "utf8")) : [],
  );
  try {
    for (const theme of THEMES) {
      const context = await browser.newContext({
        viewport: VIEWPORT,
        deviceScaleFactor: 1,
        colorScheme: theme,
        reducedMotion: "reduce",
        locale: "en-US",
        timezoneId: "UTC",
      });
      await context.addInitScript((t) => {
        localStorage.setItem("ladle-theme", t);
        localStorage.setItem("language", "en");
      }, theme);
      const page = await context.newPage();
      for (const id of stories) {
        const name = `${id}--${theme}`;
        await page.goto(
          `http://127.0.0.1:${port}/?story=${encodeURIComponent(id)}&mode=preview`,
        );
        await page
          .waitForSelector("[data-storyloaded]", { timeout: 30_000 })
          .catch(() => {});
        await page.addStyleTag({ content: PINNED_CSS });
        await page.evaluate(() => document.fonts.ready);
        await page.waitForLoadState("networkidle");
        await page.waitForTimeout(250);
        const shot = await page.screenshot({
          fullPage: true,
          animations: "disabled",
          caret: "hide",
        });
        const diff = compare(name, shot);
        if (diff) failures.push(diff);
        for (const v of await audit(page, axeSource)) {
          for (const node of v.nodes) {
            seen.add(`${name} ${v.id} ${node.target}`);
            violations.push({
              key: `${name} ${v.id} ${node.target}`,
              text: `${name}: axe ${v.id} (${v.impact}) ${node.target} — ${node.summary}`,
            });
          }
        }
        console.log(`${diff ? "✗" : "✓"} ${name}`);
      }
      await context.close();
    }
  } finally {
    await browser.close();
    server.close();
  }
  if (acceptContrast) {
    writeFileSync(knownFile, `${JSON.stringify([...seen].sort(), null, 2)}\n`);
    console.log(`Wrote ${seen.size} known violations to ${knownFile}`);
  } else {
    for (const v of violations) if (!known.has(v.key)) failures.push(v.text);
    if (!only) {
      for (const k of known) {
        if (!seen.has(k))
          failures.push(`fixed, remove from known-violations.json: ${k}`);
      }
    }
  }
  if (update)
    console.log(
      `Wrote ${stories.length * THEMES.length} baselines to ${baselines}`,
    );
  if (failures.length) {
    console.error(
      `\n${failures.length} failure(s):\n  ${failures.join("\n  ")}`,
    );
    process.exit(1);
  }
}

await main();
