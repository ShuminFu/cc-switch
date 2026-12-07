import { describe, expect, it } from "vitest";
import { decodeBase64Utf8, tryDecodeBase64Utf8 } from "@/lib/utils/base64";

// Bytes chosen so the standard alphabet needs both '+' and '/'.
const TEXT = "<<??>>~~é";
const STANDARD = Buffer.from(TEXT, "utf8").toString("base64");
const URL_SAFE = Buffer.from(TEXT, "utf8").toString("base64url");

describe("tryDecodeBase64Utf8", () => {
  it("uses inputs that exercise every alphabet difference", () => {
    expect(STANDARD).toMatch(/\+/);
    expect(STANDARD).toMatch(/\//);
    expect(STANDARD).toMatch(/=$/);
    expect(URL_SAFE).toMatch(/-/);
    expect(URL_SAFE).toMatch(/_/);
    expect(URL_SAFE).not.toContain("=");
  });

  it("decodes standard Base64", () => {
    expect(tryDecodeBase64Utf8(STANDARD)).toBe(TEXT);
  });

  it("decodes standard Base64 without padding", () => {
    expect(tryDecodeBase64Utf8(STANDARD.replace(/=+$/, ""))).toBe(TEXT);
  });

  it("decodes URL-safe Base64 with or without padding", () => {
    expect(tryDecodeBase64Utf8(URL_SAFE)).toBe(TEXT);
    const padding = "=".repeat((4 - (URL_SAFE.length % 4)) % 4);
    expect(tryDecodeBase64Utf8(URL_SAFE + padding)).toBe(TEXT);
  });

  it("restores '+' that URL parsing turned into a space", () => {
    expect(tryDecodeBase64Utf8(STANDARD.replace(/\+/g, " "))).toBe(TEXT);
  });

  it("ignores surrounding line breaks", () => {
    expect(tryDecodeBase64Utf8(`\r\n${STANDARD}\n`)).toBe(TEXT);
  });

  it.each([
    ["an empty string", ""],
    ["characters outside both alphabets", "!!!"],
    ["a length that cannot be Base64", "QUJDR"],
    ["padding in the middle", "QQ==QQ=="],
    ["inner whitespace other than spaces", "QUJD\tRA=="],
    ["invalid UTF-8", Buffer.from([0xff, 0xfe, 0xfd]).toString("base64")],
  ])("returns null for %s", (_label, input) => {
    expect(tryDecodeBase64Utf8(input)).toBeNull();
  });
});

describe("decodeBase64Utf8", () => {
  it("decodes URL-safe Base64", () => {
    expect(decodeBase64Utf8(URL_SAFE)).toBe(TEXT);
  });

  it("still returns undecodable input unchanged", () => {
    expect(decodeBase64Utf8("!!!")).toBe("!!!");
  });
});
