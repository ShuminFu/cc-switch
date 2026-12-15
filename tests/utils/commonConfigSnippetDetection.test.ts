import { describe, expect, it } from "vitest";
import {
  hasCommonConfigSnippet,
  hasTomlCommonConfigSnippet,
} from "@/utils/providerConfigUtils";

// CCS-244 follow-up: a snippet that sets nothing must not count as present,
// or every provider without a stored flag is inferred as opted in.
describe("common config snippet detection", () => {
  const toml = 'model = "gpt-5"\n\n[tui]\nnotifications = true\n';
  const json = JSON.stringify({ env: { A: "1" }, includeCoAuthoredBy: false });

  it("treats a comment-only or empty-table TOML snippet as absent", () => {
    expect(
      hasTomlCommonConfigSnippet(
        toml,
        "# Common Codex config\n# Add your common TOML configuration here",
      ),
    ).toBe(false);
    expect(hasTomlCommonConfigSnippet(toml, "[tui]\n")).toBe(false);
    expect(hasTomlCommonConfigSnippet(toml, "   \n")).toBe(false);
  });

  it("still finds a TOML snippet that sets values", () => {
    expect(
      hasTomlCommonConfigSnippet(toml, "[tui]\nnotifications = true"),
    ).toBe(true);
    expect(hasTomlCommonConfigSnippet(toml, 'model = "gpt-4"')).toBe(false);
  });

  it("treats an empty JSON snippet as absent", () => {
    expect(hasCommonConfigSnippet(json, "{}")).toBe(false);
    expect(hasCommonConfigSnippet(json, '{ "env": {} }')).toBe(false);
  });

  it("still finds a JSON snippet that sets values", () => {
    expect(
      hasCommonConfigSnippet(json, '{ "includeCoAuthoredBy": false }'),
    ).toBe(true);
    expect(hasCommonConfigSnippet(json, '{ "env": { "A": "2" } }')).toBe(false);
  });
});
