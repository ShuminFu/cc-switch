import type { TFunction } from "i18next";
import { describe, expect, it } from "vitest";
import { createProviderSchema } from "@/lib/schemas/provider";

const t = ((key: string) => key) as unknown as TFunction;
const schema = createProviderSchema(t);

const base = {
  name: "Provider",
  websiteUrl: "",
  settingsConfig: "{}",
};

function messages(input: Record<string, unknown>): string[] {
  const result = schema.safeParse(input);
  return result.success ? [] : result.error.issues.map((i) => i.message);
}

describe("providerSchema (CCS-124)", () => {
  it("accepts a valid provider", () => {
    expect(messages(base)).toEqual([]);
    expect(
      messages({ ...base, settingsConfig: '{"env":{"A":"b"}}' }),
    ).toEqual([]);
  });

  it("requires a non-blank name", () => {
    expect(messages({ ...base, name: "" })).toEqual([
      "providerForm.fillSupplierName",
    ]);
    expect(messages({ ...base, name: "   " })).toEqual([
      "providerForm.fillSupplierName",
    ]);
  });

  it.each(["null", "[]", "1", '"text"', "true"])(
    "rejects non-object settingsConfig %s",
    (settingsConfig) => {
      expect(messages({ ...base, settingsConfig })).toEqual([
        "providerForm.validation.configMustBeObject",
      ]);
    },
  );

  it("reports JSON syntax errors and empty config", () => {
    expect(messages({ ...base, settingsConfig: "{" })[0]).toMatch(
      /^providerForm\.validation\.json/,
    );
    expect(messages({ ...base, settingsConfig: "" })).toContain(
      "providerForm.validation.configRequired",
    );
  });

  it("validates websiteUrl", () => {
    expect(messages({ ...base, websiteUrl: "not a url" })).toEqual([
      "providerForm.validation.invalidUrl",
    ]);
    expect(messages({ ...base, websiteUrl: "https://example.com" })).toEqual(
      [],
    );
  });
});
