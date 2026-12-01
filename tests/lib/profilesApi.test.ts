import { beforeEach, describe, expect, it, vi } from "vitest";

const { commands } = vi.hoisted(() => ({
  commands: {
    applyProfile: vi.fn(async () => ({ status: "ok", data: ["one"] })),
    applyProfileAllScopes: vi.fn(async () => ({
      status: "ok",
      data: ["claude: a", "gemini: b"],
    })),
  },
}));
vi.mock("@/lib/api/bindings/profiles", () => ({ commands }));

import { profilesApi } from "@/lib/api/profiles";

describe("profilesApi.apply (FEAT-06)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("applies a single scope through applyProfile", async () => {
    expect(await profilesApi.apply("p1", "gemini")).toEqual(["one"]);
    expect(commands.applyProfile).toHaveBeenCalledWith("p1", "gemini");
    expect(commands.applyProfileAllScopes).not.toHaveBeenCalled();
  });

  it('"all" applies every captured scope in one call', async () => {
    expect(await profilesApi.apply("p1", "all")).toEqual([
      "claude: a",
      "gemini: b",
    ]);
    expect(commands.applyProfileAllScopes).toHaveBeenCalledWith("p1");
    expect(commands.applyProfile).not.toHaveBeenCalled();
  });
});
