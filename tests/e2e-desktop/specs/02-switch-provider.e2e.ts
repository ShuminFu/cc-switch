// DX-04 smoke 2: switching provider updates the UI and the live config.
import { $, browser, expect } from "@wdio/globals";
import { PROVIDERS, readClaudeLiveSettings } from "../support/home.ts";

describe("switch provider", () => {
  it("makes the other provider current and writes its live config", async () => {
    const home = process.env.CC_SWITCH_E2E_HOME;
    if (!home) throw new Error("CC_SWITCH_E2E_HOME is not set");

    const beta = $(`[data-testid="provider-card-${PROVIDERS.beta.id}"]`);
    await beta.waitForDisplayed({ timeout: 60_000 });
    // The card actions appear on hover.
    await beta.moveTo();
    await beta.$("button=Enable").click();

    await expect(beta).toHaveAttribute("data-current", "true");
    await expect(
      $(`[data-testid="provider-card-${PROVIDERS.alpha.id}"]`),
    ).toHaveAttribute("data-current", "false");

    await browser.waitUntil(
      () => {
        try {
          return (
            readClaudeLiveSettings(home).env?.ANTHROPIC_BASE_URL ===
            PROVIDERS.beta.baseUrl
          );
        } catch {
          return false; // not written yet
        }
      },
      {
        timeout: 15_000,
        timeoutMsg: "live ~/.claude/settings.json was not updated",
      },
    );
  });
});
