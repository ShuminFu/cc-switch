// DX-04 smoke 3: the settings page opens from the header.
import { $, expect } from "@wdio/globals";

describe("settings", () => {
  it("opens the settings page with its tabs", async () => {
    const button = $('button[aria-label="Settings"]');
    await button.waitForClickable({ timeout: 60_000 });
    await button.click();

    const general = $('[role="tab"]=General');
    await expect(general).toBeDisplayed();
    await expect(general).toHaveAttribute("data-state", "active");
    await expect($('[role="tab"]=Routing')).toBeDisplayed();
  });
});
