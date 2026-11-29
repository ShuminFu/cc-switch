import { describe, expect, it } from "vitest";
import { tryDecodeBase64Utf8, decodeBase64Utf8 } from "@/lib/utils/base64";

const enc = (s: string) =>
  btoa(String.fromCharCode(...new TextEncoder().encode(s)));

describe("tryDecodeBase64Utf8 (DL-01)", () => {
  it("decodes standard base64 with UTF-8", () => {
    expect(tryDecodeBase64Utf8(enc("你好 prompt"))).toBe("你好 prompt");
  });

  it("decodes URL-safe base64 the same way the backend does", () => {
    const text = "??>>~~ ünïcødé";
    const urlSafe = enc(text)
      .replace(/\+/g, "-")
      .replace(/\//g, "_")
      .replace(/=+$/, "");
    expect(urlSafe).toMatch(/[-_]/);
    expect(tryDecodeBase64Utf8(urlSafe)).toBe(text);
  });

  it("restores '+' that URL parsing turned into spaces", () => {
    const b64 = enc("??>>");
    expect(b64).toContain("+");
    expect(tryDecodeBase64Utf8(b64.replace(/\+/g, " "))).toBe("??>>");
  });

  it("returns null for undecodable or non-UTF-8 payloads", () => {
    expect(tryDecodeBase64Utf8("not base64 !!!")).toBeNull();
    expect(tryDecodeBase64Utf8(btoa("\xff\xfe\xfd"))).toBeNull();
    expect(tryDecodeBase64Utf8("")).toBeNull();
  });

  it("lenient wrapper falls back to the raw input", () => {
    expect(decodeBase64Utf8("not base64 !!!")).toBe("not base64 !!!");
  });
});
