import { describe, expect, it } from "vitest";
import { decodeBase64Utf8 } from "@/lib/utils/base64";

describe("decodeBase64Utf8", () => {
  it("decodes URL-safe base64 like the backend decoder (CCS-026)", () => {
    const text = "?>?>~ 提示词";
    const urlSafe = Buffer.from(text).toString("base64url");
    expect(urlSafe).toMatch(/[-_]/);
    expect(decodeBase64Utf8(urlSafe)).toBe(text);
  });

  it("still decodes standard base64 and unpadded input", () => {
    const standard = Buffer.from("hello world").toString("base64");
    expect(decodeBase64Utf8(standard)).toBe("hello world");
    expect(decodeBase64Utf8(standard.replace(/=+$/, ""))).toBe("hello world");
  });
});
