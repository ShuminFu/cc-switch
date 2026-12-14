import { describe, expect, it } from "vitest";

const CJK = /[぀-ヿ㐀-鿿]/;
const TEXT_FIELDS = ["name", "description", "label"] as const;
const KEY_FIELDS = ["nameKey", "descriptionKey", "labelKey"] as const;

const modules = import.meta.glob("../../src/config/**/*.{ts,tsx}", {
  eager: true,
}) as Record<string, Record<string, unknown>>;

const findUnlocalized = (
  value: unknown,
  path: string,
  hasKeyAncestor: boolean,
  seen: Set<unknown>,
  out: string[],
) => {
  if (!value || typeof value !== "object" || seen.has(value)) return;
  seen.add(value);
  if (Array.isArray(value)) {
    value.forEach((item, idx) =>
      findUnlocalized(item, `${path}[${idx}]`, hasKeyAncestor, seen, out),
    );
    return;
  }
  const record = value as Record<string, unknown>;
  const localized =
    hasKeyAncestor || KEY_FIELDS.some((key) => typeof record[key] === "string");
  if (!localized) {
    for (const field of TEXT_FIELDS) {
      const text = record[field];
      if (typeof text === "string" && CJK.test(text)) {
        out.push(`${path}.${field} = ${JSON.stringify(text)}`);
      }
    }
  }
  for (const [key, child] of Object.entries(record)) {
    findUnlocalized(child, `${path}.${key}`, localized, seen, out);
  }
};

describe("preset i18n (CCS-170)", () => {
  it("every CJK name/description/label under src/config has an i18n key", () => {
    const out: string[] = [];
    const seen = new Set<unknown>();
    for (const [file, mod] of Object.entries(modules)) {
      for (const [exportName, value] of Object.entries(mod)) {
        findUnlocalized(value, `${file}#${exportName}`, false, seen, out);
      }
    }
    expect(out).toEqual([]);
  });
});
