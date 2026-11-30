import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AppId } from "@/lib/api";

const mocks = vi.hoisted(() => ({
  inspectCodexToml: vi.fn(),
  openclawGetLiveProvider: vi.fn(),
  hermesGetLiveProvider: vi.fn(),
}));

vi.mock("@/hooks/useCodexToml", () => ({
  inspectCodexToml: mocks.inspectCodexToml,
}));
vi.mock("@/lib/api", () => ({
  openclawApi: { getLiveProvider: mocks.openclawGetLiveProvider },
}));
vi.mock("@/lib/api/hermes", () => ({
  hermesApi: { getLiveProvider: mocks.hermesGetLiveProvider },
}));

import {
  PROVIDER_DIALOG_ADAPTERS,
  buildAddProviderExtras,
  collectCustomEndpointUrls,
  editedProviderId,
  getProviderDialogAdapter,
  mergeLiveSettings,
  showsUniversalProviderTab,
  toCustomEndpoints,
} from "@/components/providers/forms/adapters/dialogAdapters";
import type { ProviderFormValues } from "@/components/providers/forms/adapters/types";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";

const ALL_APPS: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

const values = (
  overrides: Partial<ProviderFormValues> = {},
): ProviderFormValues => ({
  name: "p",
  websiteUrl: "",
  settingsConfig: "{}",
  ...overrides,
});

beforeEach(() => {
  vi.clearAllMocks();
});

describe("REF-10: provider dialog adapters", () => {
  it("covers every app", () => {
    expect(Object.keys(PROVIDER_DIALOG_ADAPTERS).sort()).toEqual(
      [...ALL_APPS].sort(),
    );
  });

  it("offers the universal tab only where the old dialog did", () => {
    const shown = ALL_APPS.filter(showsUniversalProviderTab);
    expect(shown.sort()).toEqual(["claude", "codex", "gemini"]);
  });

  describe("buildAddProviderExtras", () => {
    it("adds nothing for a plain provider", () => {
      for (const appId of ALL_APPS) {
        expect(buildAddProviderExtras(appId, values())).toEqual({});
      }
    });

    it("sets the official-seed flag for Codex / Claude Desktop presets", () => {
      const codexOfficial = codexProviderPresets.findIndex(
        (p) => p.category === "official",
      );
      const codexThirdParty = codexProviderPresets.findIndex(
        (p) => p.category !== "official",
      );
      expect(codexOfficial).toBeGreaterThanOrEqual(0);
      expect(
        buildAddProviderExtras(
          "codex",
          values({
            presetId: `codex-${codexOfficial}`,
            presetCategory: "official",
          }),
        ),
      ).toEqual({ ensureCodexOfficialSeed: true });
      // A preset was chosen but it is not the official one: flag is false
      expect(
        buildAddProviderExtras(
          "codex",
          values({ presetId: `codex-${codexThirdParty}` }),
        ),
      ).toEqual({ ensureCodexOfficialSeed: false });

      const desktopOfficial = claudeDesktopProviderPresets.findIndex(
        (p) => p.category === "official",
      );
      expect(desktopOfficial).toBeGreaterThanOrEqual(0);
      expect(
        buildAddProviderExtras(
          "claude-desktop",
          values({
            presetId: `claude-desktop-${desktopOfficial}`,
            presetCategory: "official",
          }),
        ),
      ).toEqual({ ensureClaudeDesktopOfficialSeed: true });

      // Other apps never get a seed flag
      expect(
        buildAddProviderExtras(
          "claude",
          values({ presetId: "claude-0", presetCategory: "official" }),
        ),
      ).toEqual({});
    });

    it("passes the provider key only for apps whose key is editable", () => {
      for (const appId of ["opencode", "openclaw", "hermes"] as const) {
        expect(
          buildAddProviderExtras(appId, values({ providerKey: "my-key" })),
        ).toEqual({ providerKey: "my-key" });
      }
      expect(
        buildAddProviderExtras("claude", values({ providerKey: "my-key" })),
      ).toEqual({});
    });

    it("passes suggested defaults only for OpenClaw", () => {
      const suggestedDefaults = { model: { primary: "p/m" } };
      expect(
        buildAddProviderExtras("openclaw", values({ suggestedDefaults })),
      ).toEqual({ suggestedDefaults });
      expect(
        buildAddProviderExtras("hermes", values({ suggestedDefaults })),
      ).toEqual({});
    });
  });

  describe("collectCustomEndpointUrls", () => {
    it("reads each app's base URL from its settings shape", async () => {
      mocks.inspectCodexToml.mockResolvedValue({
        baseUrl: "https://codex.example/v1/",
      });
      const cases: [AppId, Record<string, unknown>, string[]][] = [
        [
          "claude",
          { env: { ANTHROPIC_BASE_URL: "https://a.example/" } },
          ["https://a.example"],
        ],
        [
          "claude-desktop",
          { env: { ANTHROPIC_BASE_URL: "https://d.example" } },
          ["https://d.example"],
        ],
        ["codex", { config: 'base_url = "x"' }, ["https://codex.example/v1"]],
        [
          "gemini",
          { env: { GOOGLE_GEMINI_BASE_URL: "https://g.example" } },
          ["https://g.example"],
        ],
        [
          "grokbuild",
          {
            config:
              '[models]\ndefault = "m"\n[model.m]\nbase_url = "https://grok.example/v1/"\n',
          },
          ["https://grok.example/v1"],
        ],
        [
          "opencode",
          { options: { baseURL: "https://oc.example" } },
          ["https://oc.example"],
        ],
        [
          "openclaw",
          { baseUrl: "https://claw.example" },
          ["https://claw.example"],
        ],
        [
          "hermes",
          { base_url: "https://hermes.example" },
          ["https://hermes.example"],
        ],
      ];
      for (const [appId, config, expected] of cases) {
        expect(await collectCustomEndpointUrls(appId, {}, config)).toEqual(
          expected,
        );
      }
      expect(mocks.inspectCodexToml).toHaveBeenCalledWith('base_url = "x"');
    });

    it("ignores other apps' fields and non-http values", async () => {
      expect(
        await collectCustomEndpointUrls(
          "claude",
          {},
          { env: { GOOGLE_GEMINI_BASE_URL: "https://g.example" } },
        ),
      ).toEqual([]);
      expect(
        await collectCustomEndpointUrls("hermes", {}, { base_url: "ftp://x" }),
      ).toEqual([]);
    });

    it("tolerates a failing Codex TOML read", async () => {
      mocks.inspectCodexToml.mockRejectedValue(new Error("ipc"));
      expect(
        await collectCustomEndpointUrls("codex", {}, { config: "bad" }),
      ).toEqual([]);
    });

    it("puts the preset's endpoint candidates first, deduplicated", async () => {
      const index = providerPresets.findIndex(
        (p) => (p.endpointCandidates?.length ?? 0) > 0,
      );
      expect(index).toBeGreaterThanOrEqual(0);
      const candidates = providerPresets[index].endpointCandidates!.map((u) =>
        u.trim().replace(/\/+$/, ""),
      );
      const urls = await collectCustomEndpointUrls(
        "claude",
        { presetId: `claude-${index}` },
        { env: { ANTHROPIC_BASE_URL: candidates[0] + "/" } },
      );
      expect(urls).toEqual(
        Array.from(new Set(candidates.filter((u) => u.startsWith("http")))),
      );
    });

    it("adds the Claude Desktop preset's base URL", async () => {
      const index = claudeDesktopProviderPresets.findIndex((p) =>
        p.baseUrl?.startsWith("http"),
      );
      expect(index).toBeGreaterThanOrEqual(0);
      const urls = await collectCustomEndpointUrls(
        "claude-desktop",
        { presetId: `claude-desktop-${index}` },
        {},
      );
      expect(urls).toContain(
        claudeDesktopProviderPresets[index].baseUrl.replace(/\/+$/, ""),
      );
    });

    it("skips out-of-range and foreign preset ids", async () => {
      expect(
        await collectCustomEndpointUrls(
          "gemini",
          { presetId: `gemini-${geminiProviderPresets.length}` },
          {},
        ),
      ).toEqual([]);
      expect(
        await collectCustomEndpointUrls("gemini", { presetId: "custom" }, {}),
      ).toEqual([]);
    });
  });

  it("toCustomEndpoints stamps every URL with the same time", () => {
    expect(toCustomEndpoints(["https://a", "https://b"], 42)).toEqual({
      "https://a": { url: "https://a", addedAt: 42, lastUsed: undefined },
      "https://b": { url: "https://b", addedAt: 42, lastUsed: undefined },
    });
  });

  it("editedProviderId renames only additive apps, with a non-blank key", () => {
    expect(editedProviderId("openclaw", { providerKey: " new " }, "old")).toBe(
      "new",
    );
    expect(editedProviderId("openclaw", { providerKey: "  " }, "old")).toBe(
      "old",
    );
    expect(editedProviderId("claude", { providerKey: "new" }, "old")).toBe(
      "old",
    );
  });

  describe("mergeLiveSettings", () => {
    const stored = { env: { A: "db" }, modelCatalog: { m: 1 } };
    const live = { env: { A: "live" } };

    it("prefers live settings, falling back to the stored ones", () => {
      expect(mergeLiveSettings("claude", live, stored)).toBe(live);
      expect(mergeLiveSettings("claude", null, stored)).toBe(stored);
      expect(mergeLiveSettings("claude", null, undefined)).toEqual({});
    });

    it("keeps Codex's stored modelCatalog over the live settings", () => {
      expect(mergeLiveSettings("codex", live, stored)).toEqual({
        env: { A: "live" },
        modelCatalog: { m: 1 },
      });
      expect(mergeLiveSettings("codex", live, { env: {} })).toBe(live);
      // Other apps never pin stored keys
      expect(mergeLiveSettings("gemini", live, stored)).toBe(live);
    });
  });

  describe("live settings source", () => {
    it("matches the old edit-dialog branches", () => {
      const source = Object.fromEntries(
        ALL_APPS.map((a) => [a, getProviderDialogAdapter(a).liveSettings]),
      );
      expect(source).toEqual({
        claude: "currentProvider",
        "claude-desktop": "currentProvider",
        codex: "currentProvider",
        gemini: "currentProvider",
        grokbuild: "currentProvider",
        opencode: "none",
        openclaw: "providerFragment",
        hermes: "providerFragment",
      });
    });

    it("loads OpenClaw / Hermes fragments from their own APIs", async () => {
      mocks.openclawGetLiveProvider.mockResolvedValue({ baseUrl: "c" });
      mocks.hermesGetLiveProvider.mockResolvedValue({ base_url: "h" });
      await expect(
        getProviderDialogAdapter("openclaw").loadLiveFragment?.("p1"),
      ).resolves.toEqual({ baseUrl: "c" });
      await expect(
        getProviderDialogAdapter("hermes").loadLiveFragment?.("p2"),
      ).resolves.toEqual({ base_url: "h" });
      expect(mocks.openclawGetLiveProvider).toHaveBeenCalledWith("p1");
      expect(mocks.hermesGetLiveProvider).toHaveBeenCalledWith("p2");
    });
  });
});
