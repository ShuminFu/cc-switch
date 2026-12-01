import { beforeEach, describe, expect, it, vi } from "vitest";

const { commands } = vi.hoisted(() => ({
  commands: {
    applyProfile: vi.fn(async () => ({ status: "ok", data: ["one"] })),
    applyProfileAllScopes: vi.fn(async () => ({
      status: "ok",
      data: ["claude: a", "gemini: b"],
    })),
    publishSharedProject: vi.fn(async () => ({
      status: "ok",
      data: { fileName: "Team.json", backend: "s3", remotePath: "s3://b/k" },
    })),
    listSharedProjects: vi.fn(async () => ({ status: "ok", data: [] })),
    importSharedProject: vi.fn(async () => ({
      status: "error",
      error: { code: "LOCALIZED", message: "x", key: "k", en: "Not found" },
    })),
    unpublishSharedProject: vi.fn(async () => ({ status: "ok", data: null })),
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

describe("profilesApi shared projects (FEAT-07)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("passes ids and file names through to the commands", async () => {
    expect((await profilesApi.publishShared("p1")).fileName).toBe("Team.json");
    expect(commands.publishSharedProject).toHaveBeenCalledWith("p1");
    expect(await profilesApi.listShared()).toEqual([]);
    await profilesApi.unpublishShared("Team.json");
    expect(commands.unpublishSharedProject).toHaveBeenCalledWith("Team.json");
  });

  it("rejects when the backend returns an error", async () => {
    await expect(profilesApi.importShared("Team.json")).rejects.toBeTruthy();
    expect(commands.importSharedProject).toHaveBeenCalledWith("Team.json");
  });
});
