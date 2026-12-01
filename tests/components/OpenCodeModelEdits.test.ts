import { describe, expect, it } from "vitest";
import {
  parseLooseJson,
  renameHeader,
  renameKey,
  renameModelExtraField,
  withModelLimit,
  withoutModelOption,
} from "@/components/providers/forms/opencode/opencodeModelEdits";

/** CCS-1211: the record edits split out of OpenCodeFormFields. */
describe("opencodeModelEdits", () => {
  it("renameKey keeps the entry's position", () => {
    const renamed = renameKey({ a: 1, b: 2, c: 3 }, "b", "x");
    expect(Object.keys(renamed)).toEqual(["a", "x", "c"]);
    expect(renamed.x).toBe(2);
  });

  it("renameHeader rejects empty, unchanged and case-insensitive duplicates", () => {
    const headers = { "X-One": "1", "X-Two": "2" };
    expect(renameHeader(headers, "X-One", " ")).toBeNull();
    expect(renameHeader(headers, "X-One", "X-One")).toBeNull();
    expect(renameHeader(headers, "X-One", "x-two")).toBeNull();
    expect(renameHeader(headers, "X-One", " X-Three ")).toEqual({
      "X-Three": "1",
      "X-Two": "2",
    });
  });

  it("withModelLimit sets, clears and validates limits", () => {
    const models = { m: { name: "M", limit: { context: 10 } } };
    expect(withModelLimit(models, "m", "output", "20.7")).toEqual({
      m: { name: "M", limit: { context: 10, output: 20 } },
    });
    expect(withModelLimit(models, "m", "context", "")).toEqual({
      m: { name: "M" },
    });
    expect(withModelLimit(models, "m", "context", "-1")).toBeNull();
    expect(withModelLimit(models, "m", "context", "abc")).toBeNull();
  });

  it("withoutModelOption drops the options object once empty", () => {
    expect(
      withoutModelOption({ name: "M", options: { a: 1, b: 2 } }, "a"),
    ).toEqual({ name: "M", options: { b: 2 } });
    expect(withoutModelOption({ name: "M", options: { a: 1 } }, "a")).toEqual({
      name: "M",
      options: undefined,
    });
  });

  it("renameModelExtraField rejects reserved and existing names", () => {
    const model = { name: "M", variants: { x: 1 }, cost: 2 };
    expect(renameModelExtraField(model, "cost", "name")).toBeNull();
    expect(renameModelExtraField(model, "cost", "variants")).toBeNull();
    expect(renameModelExtraField(model, "cost", "")).toBeNull();
    expect(renameModelExtraField(model, "cost", "price")).toEqual({
      name: "M",
      variants: { x: 1 },
      price: 2,
    });
  });

  it("parseLooseJson parses JSON and keeps other text", () => {
    expect(parseLooseJson('{"a":1}')).toEqual({ a: 1 });
    expect(parseLooseJson("true")).toBe(true);
    expect(parseLooseJson("plain")).toBe("plain");
  });
});
