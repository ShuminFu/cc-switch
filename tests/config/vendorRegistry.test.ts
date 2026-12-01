import { afterEach, describe, expect, it } from "vitest";
import {
  VENDORS,
  VENDOR_APPS,
  VENDOR_ENTRY_KEYS,
  VENDOR_META_KEYS,
  VENDOR_PROTOCOLS,
  type VendorApp,
  type VendorEntry,
} from "@/config/vendors/registry";
import {
  applyPatch,
  presetList,
  vendorApps,
} from "@/config/vendors/projections";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";

const all: Record<VendorApp, { name: string }[]> = {
  claude: providerPresets,
  claudeDesktop: claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  hermes: hermesProviderPresets,
  openclaw: openclawProviderPresets,
  opencode: opencodeProviderPresets,
};

const registry = VENDORS as Record<string, VendorEntry>;

describe("vendor registry (REF-18)", () => {
  it("every registry vendor's metadata reaches every app's preset, unless that app overrides it", () => {
    const mismatches: string[] = [];
    for (const [app, presets] of Object.entries(all) as [
      VendorApp,
      { name: string }[],
    ][]) {
      for (const preset of presets) {
        const entry = registry[preset.name];
        if (!entry) continue;
        const patch = entry.overrides?.[app] ?? {};
        for (const field of VENDOR_META_KEYS) {
          if (entry[field] === undefined || field in patch) continue;
          if ((preset as Record<string, unknown>)[field] !== entry[field]) {
            mismatches.push(`${app}/${preset.name}.${field}`);
          }
        }
      }
    }
    expect(mismatches).toEqual([]);
  });

  it("each app lists exactly the registry vendors published to it", () => {
    for (const app of VENDOR_APPS) {
      const names = new Set(all[app].map((p) => p.name));
      for (const [name, entry] of Object.entries(registry)) {
        expect(names.has(name), `${app}/${name}`).toBe(
          vendorApps(entry).includes(app),
        );
      }
    }
  });

  it("registry entries are used by at least two apps and are JSON-serialisable", () => {
    for (const [name, entry] of Object.entries(registry)) {
      expect(vendorApps(entry).length, name).toBeGreaterThanOrEqual(2);
    }
    expect(JSON.parse(JSON.stringify(VENDORS))).toEqual(VENDORS);
  });

  it("registry.json only uses known fields, categories, apps, protocols and models", () => {
    const categories = [
      "official",
      "cn_official",
      "cloud_provider",
      "aggregator",
      "third_party",
      "custom",
    ];
    for (const [name, entry] of Object.entries(registry)) {
      expect(typeof entry.websiteUrl, name).toBe("string");
      for (const key of Object.keys(entry)) {
        expect(VENDOR_ENTRY_KEYS as readonly string[], name).toContain(key);
      }
      if (entry.category) expect(categories, name).toContain(entry.category);
      for (const app of entry.apps ?? []) {
        expect(VENDOR_APPS as readonly string[], name).toContain(app);
      }
      for (const [protocol, spec] of Object.entries(entry.endpoints ?? {})) {
        expect(VENDOR_PROTOCOLS as readonly string[], name).toContain(protocol);
        expect(typeof spec.baseUrl, `${name}.${protocol}`).toBe("string");
      }
      const ids = (entry.models ?? []).map((m) => m.id);
      expect(new Set(ids).size, name).toBe(ids.length);
      for (const app of [
        ...Object.keys(entry.defaults ?? {}),
        ...Object.keys(entry.overrides ?? {}),
      ]) {
        expect(VENDOR_APPS as readonly string[], name).toContain(app);
      }
      const d = entry.defaults ?? {};
      for (const ref of [
        ...(d.codex?.catalog ?? []),
        ...(d.openclaw?.models ?? []),
        ...(d.hermes?.models ?? []),
      ]) {
        const id = typeof ref === "string" ? ref : ref.id;
        expect(ids, `${name}: model ref ${id}`).toContain(id);
      }
    }
  });
});

describe("one registry entry per vendor (REF-18 acceptance)", () => {
  const NAME = "Example Multi-Protocol Vendor";
  afterEach(() => {
    delete registry[NAME];
  });

  it("a vendor with endpoints for every protocol yields a preset in every app", () => {
    registry[NAME] = {
      websiteUrl: "https://example.com",
      apiKeyUrl: "https://example.com/keys",
      category: "third_party",
      providerId: "example",
      endpoints: {
        anthropic: { baseUrl: "https://api.example.com/anthropic" },
        openaiChat: { baseUrl: "https://api.example.com/v1" },
        openaiResponses: {
          baseUrl: "https://api.example.com/v1",
          endpointCandidates: ["https://api.example.com/v1"],
        },
        gemini: { baseUrl: "https://api.example.com/gemini" },
      },
      models: [
        { id: "example-pro", name: "Example Pro", contextWindow: 256000 },
        { id: "example-flash", name: "Example Flash", alias: "Flash" },
      ],
      defaults: { claude: { model: "example-pro", haiku: "example-flash" } },
    };

    const projected = Object.fromEntries(
      VENDOR_APPS.map((app) => [
        app,
        presetList<Record<string, unknown> & { name: string }>(app, []).find(
          (p) => p.name === NAME,
        ),
      ]),
    ) as Record<VendorApp, Record<string, any> | undefined>;

    for (const app of VENDOR_APPS) {
      expect(projected[app], app).toBeDefined();
      expect(projected[app]!.websiteUrl, app).toBe("https://example.com");
      expect(projected[app]!.apiKeyUrl, app).toBe("https://example.com/keys");
    }
    const { claude, claudeDesktop, codex, gemini, openclaw, opencode, hermes } =
      projected as Record<VendorApp, Record<string, any>>;

    expect(claude.settingsConfig.env).toEqual({
      ANTHROPIC_BASE_URL: "https://api.example.com/anthropic",
      ANTHROPIC_AUTH_TOKEN: "",
      ANTHROPIC_MODEL: "example-pro",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "example-flash",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "example-pro",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "example-pro",
    });
    expect(claudeDesktop.baseUrl).toBe("https://api.example.com/anthropic");
    expect(claudeDesktop.mode).toBe("proxy");

    expect(codex.config).toContain('base_url = "https://api.example.com/v1"');
    expect(codex.config).toContain('model = "example-pro"');
    expect(codex.config).toContain('name = "example"');
    expect(codex.endpointCandidates).toEqual(["https://api.example.com/v1"]);

    expect(gemini.settingsConfig.env).toEqual({
      GOOGLE_GEMINI_BASE_URL: "https://api.example.com/gemini",
      GEMINI_MODEL: "example-pro",
    });

    expect(openclaw.settingsConfig).toEqual({
      baseUrl: "https://api.example.com/v1",
      apiKey: "",
      api: "openai-completions",
      models: [
        { id: "example-pro", name: "Example Pro", contextWindow: 256000 },
        { id: "example-flash", name: "Example Flash" },
      ],
    });
    expect(openclaw.suggestedDefaults).toEqual({
      model: {
        primary: "example/example-pro",
        fallbacks: ["example/example-flash"],
      },
      modelCatalog: {
        "example/example-pro": {},
        "example/example-flash": { alias: "Flash" },
      },
    });

    expect(opencode.settingsConfig).toEqual({
      npm: "@ai-sdk/openai-compatible",
      name: NAME,
      options: {
        baseURL: "https://api.example.com/v1",
        apiKey: "",
        setCacheKey: true,
      },
      models: {
        "example-pro": { name: "Example Pro" },
        "example-flash": { name: "Example Flash" },
      },
    });

    expect(hermes.settingsConfig).toEqual({
      name: "example",
      base_url: "https://api.example.com/v1",
      api_key: "",
      api_mode: "chat_completions",
      models: [
        { id: "example-pro", name: "Example Pro" },
        { id: "example-flash", name: "Example Flash" },
      ],
    });
    expect(hermes.suggestedDefaults).toEqual({
      model: { default: "example-pro", provider: "example" },
    });
  });

  it("only compatible apps: an Anthropic-only vendor skips Codex, Gemini and the OpenAI-only paths", () => {
    registry[NAME] = {
      websiteUrl: "https://example.com",
      endpoints: { anthropic: { baseUrl: "https://api.example.com" } },
    };
    const has = (app: VendorApp) =>
      presetList<{ name: string }>(app, []).some((p) => p.name === NAME);
    expect(VENDOR_APPS.filter(has)).toEqual([
      "claude",
      "claudeDesktop",
      "openclaw",
      "opencode",
      "hermes",
    ]);
  });

  it("inserts unlisted vendors before the trailing custom templates", () => {
    registry[NAME] = {
      websiteUrl: "https://example.com",
      endpoints: { gemini: { baseUrl: "https://api.example.com" } },
    };
    const custom = {
      name: "Custom",
      websiteUrl: "",
      category: "custom",
    } as const;
    const names = presetList<{ name: string }>("gemini", [custom]).map(
      (p) => p.name,
    );
    expect(names.at(-1)).toBe("Custom");
    expect(names).toContain(NAME);
  });
});

describe("registry patches", () => {
  it("merge objects, replace values and remove fields with null", () => {
    const target = { a: { b: 1, c: 2 }, d: [1, 2], e: "x" };
    applyPatch(target, { a: { b: 3, c: null }, d: [3], f: true });
    expect(target).toEqual({ a: { b: 3 }, d: [3], e: "x", f: true });
  });
});
