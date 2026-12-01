#!/usr/bin/env node
/**
 * AX-04: measure the virtualized lists in real Chrome.
 *
 * Builds tests/perf/virtual-lists with Vite (production), opens it in headless Chrome
 * (CHROME_PATH or google-chrome / chromium on PATH) over the DevTools
 * protocol and prints the harness result: first render (render + layout +
 * first frame) and frame times while scrolling for 5,000 sessions (flat
 * and grouped) and 500 provider cards. Budgets (docs/dev/performance.md):
 * first render < 300 ms, scrolling > 50 fps. Exits 1 when a budget is
 * missed.
 *
 * Usage: node scripts/bench-virtual-lists.mjs
 */
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build, preview } from "vite";
import react from "@vitejs/plugin-react";

const FIRST_RENDER_BUDGET_MS = 300;
const MIN_FPS = 50;

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const chromePath =
  process.env.CHROME_PATH ??
  ["google-chrome", "chromium", "chromium-browser"]
    .flatMap((bin) =>
      (process.env.PATH ?? "")
        .split(path.delimiter)
        .map((dir) => path.join(dir, bin)),
    )
    .find((file) => existsSync(file));

if (!chromePath) {
  console.error("No Chrome found; set CHROME_PATH.");
  process.exit(2);
}

// Production build (React's development build is several times slower).
const outDir = mkdtempSync(path.join(tmpdir(), "cc-switch-bench-dist-"));
const shared = {
  configFile: false,
  root: path.join(root, "tests/perf/virtual-lists"),
  plugins: [react()],
  resolve: { alias: { "@": path.join(root, "src") } },
  css: { postcss: path.join(root, "postcss.config.cjs") },
  logLevel: "warn",
};
await build({ ...shared, base: "./", build: { outDir, emptyOutDir: true } });
const server = await preview({
  ...shared,
  build: { outDir },
  preview: { port: 0, host: "127.0.0.1" },
});
const address = server.httpServer.address();
const url = `http://127.0.0.1:${address.port}/`;

const profile = mkdtempSync(path.join(tmpdir(), "cc-switch-bench-"));
const chrome = spawn(
  chromePath,
  [
    "--headless=new",
    "--no-sandbox",
    "--disable-gpu",
    "--no-first-run",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "--window-size=1280,1000",
    "about:blank",
  ],
  { stdio: ["ignore", "ignore", "pipe"] },
);

const wsUrl = await new Promise((resolve, reject) => {
  let buffer = "";
  const timer = setTimeout(
    () => reject(new Error("Chrome did not start")),
    30_000,
  );
  chrome.stderr.on("data", (chunk) => {
    buffer += chunk.toString();
    const match = /DevTools listening on (ws:\/\/\S+)/.exec(buffer);
    if (match) {
      clearTimeout(timer);
      resolve(match[1]);
    }
  });
  chrome.on("exit", () => reject(new Error("Chrome exited")));
});

const browser = new WebSocket(wsUrl);
await new Promise((resolve) => browser.addEventListener("open", resolve));
let nextId = 1;
const pending = new Map();
browser.addEventListener("message", (event) => {
  const msg = JSON.parse(event.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  }
});
const send = (method, params = {}, sessionId) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, (msg) =>
      msg.error ? reject(new Error(msg.error.message)) : resolve(msg.result),
    );
    browser.send(JSON.stringify({ id, method, params, sessionId }));
  });

let exitCode = 0;
try {
  const { targetId } = await send("Target.createTarget", { url });
  const { sessionId } = await send("Target.attachToTarget", {
    targetId,
    flatten: true,
  });
  const deadline = Date.now() + 120_000;
  let result;
  while (Date.now() < deadline) {
    const { result: value } = await send(
      "Runtime.evaluate",
      {
        expression: "JSON.stringify(window.__benchResult ?? null)",
        returnByValue: true,
      },
      sessionId,
    );
    result = JSON.parse(value.value ?? "null");
    if (result) break;
    await new Promise((r) => setTimeout(r, 500));
  }
  if (!result) throw new Error("the harness did not finish");
  if (result.error) throw new Error(result.error);
  console.table(result);
  for (const m of result) {
    if (m.firstRenderMs > FIRST_RENDER_BUDGET_MS || m.fps < MIN_FPS) {
      console.error(`${m.name}: over budget`);
      exitCode = 1;
    }
  }
  console.log(JSON.stringify(result));
} catch (error) {
  console.error(error);
  exitCode = 1;
} finally {
  browser.close();
  const exited = new Promise((resolve) => chrome.once("exit", resolve));
  chrome.kill();
  await exited;
  await new Promise((resolve) => server.httpServer.close(resolve));
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  } catch {
    // Chrome helpers may still be writing; the OS cleans tmp.
  }
  rmSync(outDir, { recursive: true, force: true });
}
process.exit(exitCode);
