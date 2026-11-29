import { describe, expect, it } from "vitest";
// @ts-expect-error - plain ESM script without type declarations
import { check } from "../../scripts/check-i18n.mjs";

describe("i18n locales", () => {
  it("have identical key sets and cover every literal key used in src/", () => {
    expect(check()).toEqual([]);
  });
});
