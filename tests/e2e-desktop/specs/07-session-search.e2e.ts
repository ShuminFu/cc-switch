// CA-11: the session manager lists the seeded Claude Code session and finds
// it by a word that only occurs in its messages.
import { $, browser, expect } from "@wdio/globals";
import { openView } from "../support/app.ts";
import { SESSION } from "../support/home.ts";

describe("session search", () => {
  it("finds the seeded session by its content", async () => {
    await openView("sessions");

    const list = $('[data-testid="session-list"]');
    await list.waitForDisplayed({ timeout: 60_000 });
    const item = () => list.$(`.//*[contains(text(), "${SESSION.marker}")]`);
    await expect(item()).toBeDisplayed();

    await $('button[aria-label="Search"]').click();
    const search = $(
      'input[placeholder="Search by content, directory, or ID"]',
    );
    await search.setValue("nothing-matches-this");
    await browser.waitUntil(async () => !(await item().isExisting()), {
      timeoutMsg: "a non-matching search still lists the session",
    });

    await search.setValue(SESSION.marker);
    await expect(item()).toBeDisplayed();
  });
});
