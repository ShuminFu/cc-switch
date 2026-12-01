// DX-04 smoke 1: the app starts and lists the seeded providers.
import { $, browser, expect } from "@wdio/globals";
import { PROVIDERS } from "../support/home.ts";

describe("app start", () => {
  it("opens the main window with the seeded providers", async () => {
    // The page title is the app's own (not localized), so only require one.
    await expect(browser).toHaveTitle(expect.stringMatching(/\S/));

    const alpha = $(`[data-testid="provider-card-${PROVIDERS.alpha.id}"]`);
    const beta = $(`[data-testid="provider-card-${PROVIDERS.beta.id}"]`);
    await alpha.waitForDisplayed({ timeout: 60_000 });
    await expect(alpha).toHaveText(
      expect.stringContaining(PROVIDERS.alpha.name),
    );
    await expect(beta).toBeDisplayed();
    await expect(alpha).toHaveAttribute("data-current", "true");
  });
});
