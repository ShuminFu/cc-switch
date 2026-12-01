// CA-11: adding an MCP server from a preset lists it and syncs it into
// Claude Code's ~/.claude.json.
import { $, expect } from "@wdio/globals";
import { openView, waitForFile } from "../support/app.ts";
import { currentHome, readClaudeJson } from "../support/home.ts";

describe("MCP servers", () => {
  it("adds a preset server and syncs it to Claude Code", async () => {
    const home = currentHome();
    await openView("mcp");

    const add = $("button*=Add MCP");
    await add.waitForClickable({ timeout: 30_000 });
    await add.click();

    await $("button=fetch").click();
    const claude = $("#enable-claude");
    if ((await claude.getAttribute("aria-checked")) !== "true") {
      await claude.click();
    }
    await expect(claude).toHaveAttribute("aria-checked", "true");
    await $("button=Add").click();

    await expect($("main*=fetch")).toBeDisplayed();
    await waitForFile(
      () => Boolean(readClaudeJson(home).mcpServers?.fetch),
      "fetch was not written to ~/.claude.json",
    );
  });
});
