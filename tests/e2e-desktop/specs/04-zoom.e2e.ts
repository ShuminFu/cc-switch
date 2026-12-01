// AX-02: at 150 % interface zoom the main views have no horizontal
// scrolling. Screenshots of every view land in ./artifacts (uploaded by
// the Desktop E2E workflow).
import { mkdirSync } from "node:fs";
import { $, browser, expect } from "@wdio/globals";

const VIEWS = [
  "providers",
  "home",
  "settings",
  "sessions",
  "mcp",
  "prompts",
  "skills",
];

const pressZoomKey = (key: string, times = 1) =>
  browser.execute(
    (k: string, n: number) => {
      for (let i = 0; i < n; i++) {
        window.dispatchEvent(
          new KeyboardEvent("keydown", { key: k, ctrlKey: true }),
        );
      }
    },
    key,
    times,
  );

const currentZoom = () =>
  browser.execute(() => document.documentElement.dataset.uiZoom ?? "1");

/** Pixels of horizontal overflow of the page and of the view container. */
const horizontalOverflow = () =>
  browser.execute(() => {
    const doc = document.documentElement;
    const main = document.querySelector("main");
    return Math.max(
      doc.scrollWidth - doc.clientWidth,
      main ? main.scrollWidth - main.clientWidth : 0,
    );
  });

describe("interface zoom", () => {
  after(async () => {
    await pressZoomKey("0");
  });

  it("has no horizontal scrolling at 150 % in the main views", async () => {
    mkdirSync("artifacts", { recursive: true });
    await $("main").waitForDisplayed({ timeout: 60_000 });

    // Ctrl/Cmd + up to the maximum: 100 % → 150 %.
    await pressZoomKey("=", 6);
    await browser.waitUntil(async () => (await currentZoom()) === "1.5", {
      timeoutMsg: "zoom did not reach 150 %",
    });

    for (const view of VIEWS) {
      // The view and the zoom are both restored from storage on reload.
      await browser.execute(
        (v: string) => localStorage.setItem("cc-switch-last-view", v),
        view,
      );
      await browser.refresh();
      await $("main").waitForDisplayed({ timeout: 60_000 });
      await browser.waitUntil(async () => (await currentZoom()) === "1.5");
      // Lazy views and their queries settle.
      await browser.pause(1500);
      await browser.saveScreenshot(`artifacts/zoom-150-${view}.png`);
      expect(await horizontalOverflow()).toBeLessThanOrEqual(1);
    }
  });
});
