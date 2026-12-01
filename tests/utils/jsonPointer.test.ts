import { describe, expect, it } from "vitest";
import { jsonPointerLabel, setJsonPointer } from "@/utils/jsonPointer";

describe("setJsonPointer (FEAT-07)", () => {
  it("sets nested object and array members without mutating the input", () => {
    const input = { env: { ANTHROPIC_AUTH_TOKEN: "" }, list: [{ apiKey: "" }] };
    const out = setJsonPointer(
      setJsonPointer(input, "/env/ANTHROPIC_AUTH_TOKEN", "sk-1"),
      "/list/0/apiKey",
      "k",
    );
    expect(out).toEqual({
      env: { ANTHROPIC_AUTH_TOKEN: "sk-1" },
      list: [{ apiKey: "k" }],
    });
    expect(input.env.ANTHROPIC_AUTH_TOKEN).toBe("");
  });

  it("unescapes ~1 and ~0", () => {
    expect(setJsonPointer({ "a/b": { "c~d": 0 } }, "/a~1b/c~0d", 1)).toEqual({
      "a/b": { "c~d": 1 },
    });
    expect(jsonPointerLabel("/headers/x~1api~0key")).toBe("x/api~key");
  });

  it("rejects pointers that don't resolve", () => {
    expect(() => setJsonPointer({}, "/missing/key", 1)).toThrow();
    expect(() => setJsonPointer({}, "no-slash", 1)).toThrow();
  });
});
