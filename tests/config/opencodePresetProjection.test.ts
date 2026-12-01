import { describe, expect, it } from "vitest";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import {
  opencodeProviderPresets,
  toOpenCodePreset,
} from "@/config/opencodeProviderPresets";

describe("OpenCode preset projection (REF-18)", () => {
  const claw = new Map(openclawProviderPresets.map((p) => [p.name, p]));

  it("maps the OpenClaw api, models and base URL template", () => {
    const zhipu = toOpenCodePreset(claw.get("Zhipu GLM")!);
    expect(zhipu.settingsConfig.npm).toBe("@ai-sdk/openai-compatible");
    expect(zhipu.settingsConfig.options?.baseURL).toBe(
      claw.get("Zhipu GLM")!.settingsConfig.baseUrl,
    );
    expect(zhipu.templateValues?.baseURL).toBeDefined();
    expect(zhipu.templateValues?.baseUrl).toBeUndefined();
    expect(zhipu).not.toHaveProperty("suggestedDefaults");
  });

  it("gives each projected preset its own template values", () => {
    const source = claw.get("Qiniu")!;
    const projected = opencodeProviderPresets.find((p) => p.name === "Qiniu")!;
    expect(projected.templateValues).toEqual(source.templateValues);
    expect(projected.templateValues).not.toBe(source.templateValues);
    expect(projected.templateValues!.apiKey).not.toBe(
      source.templateValues!.apiKey,
    );
  });

  it("applies overrides", () => {
    const p = toOpenCodePreset(claw.get("StepFun en")!, {
      setCacheKey: false,
      name: false,
      npm: "@ai-sdk/anthropic",
      baseURL: "https://example.com/v1",
    });
    expect(p.settingsConfig.options).toEqual({
      baseURL: "https://example.com/v1",
      apiKey: "",
    });
    expect(p.settingsConfig.npm).toBe("@ai-sdk/anthropic");
    expect(p.settingsConfig).not.toHaveProperty("name");
  });
});
