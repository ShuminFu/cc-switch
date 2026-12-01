import { afterEach, describe, expect, it, vi } from "vitest";

const { providers, live } = vi.hoisted(() => ({
  providers: {
    ok: {
      id: "ok",
      name: "OK",
      settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://a" } },
    },
    drifted: {
      id: "drifted",
      name: "Drifted",
      settingsConfig: { env: { ANTHROPIC_BASE_URL: 1 }, keepMe: true },
    },
  },
  live: { $schema: "x", provider: {} },
}));

vi.mock("@/lib/api/bindings/provider", () => ({
  commands: {
    getProviders: vi.fn(async () => ({ status: "ok", data: providers })),
    readLiveProviderSettings: vi.fn(async () => ({
      status: "ok",
      data: live,
    })),
  },
}));

import { providersApi } from "@/lib/api/providers";
import { vscodeApi } from "@/lib/api/vscode";

describe("settingsConfig validation at the API boundary (REF-24)", () => {
  afterEach(() => vi.restoreAllMocks());

  it("getAll warns about a drifted provider and returns the raw data", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const result = await providersApi.getAll("claude");
    expect(result).toEqual(providers);
    expect(result.drifted.settingsConfig).toBe(
      providers.drifted.settingsConfig,
    );
    expect(warn).toHaveBeenCalledTimes(1);
    expect(String(warn.mock.calls[0][0])).toContain('"drifted"');
  });

  it("does not check whole-file live configs of additive apps", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(await vscodeApi.getLiveProviderSettings("opencode")).toBe(live);
    expect(warn).not.toHaveBeenCalled();
  });
});
