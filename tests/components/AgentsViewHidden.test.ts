import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { getInitialView, VIEW_STORAGE_KEY } from "@/components/app/types";

describe("Agents placeholder view is hidden (CCS-530)", () => {
  it("a stored 'agents' view falls back to the provider list", () => {
    window.localStorage.setItem(VIEW_STORAGE_KEY, "agents");
    expect(getInitialView()).toBe("providers");
    window.localStorage.removeItem(VIEW_STORAGE_KEY);
  });

  it("the router no longer has an agents route", () => {
    const router = fs.readFileSync(
      path.resolve(__dirname, "../../src/components/app/AppViewRouter.tsx"),
      "utf8",
    );
    expect(router).not.toMatch(/case "agents"/);
    expect(router).not.toMatch(/AgentsPanel/);
  });
});
