import { describe, expect, it } from "vitest";
import { CommandError, getErrorCode, normalizeInvokeError } from "@/lib/tauri";
import { extractErrorMessage } from "@/utils/errorUtils";
import i18n from "@/i18n";

describe("CommandError (REF-03)", () => {
  it("normalizes structured backend errors", () => {
    const err = normalizeInvokeError({
      code: "INVALID_INPUT",
      message: "无效输入: x",
      params: {},
    });
    expect(err).toBeInstanceOf(CommandError);
    expect(getErrorCode(err)).toBe("INVALID_INPUT");
    // String() keeps working for legacy call sites.
    expect(String(err)).toBe("无效输入: x");
  });

  it("leaves string errors untouched", () => {
    expect(normalizeInvokeError("boom")).toBe("boom");
    expect(getErrorCode("boom")).toBeUndefined();
  });

  it("picks the UI language for localized errors", async () => {
    const previous = i18n.language;
    const raw = {
      code: "usage_script.timeout",
      message: "超时 (timeout)",
      params: { zh: "超时", en: "timeout" },
    };
    await i18n.changeLanguage("en");
    expect(extractErrorMessage(raw)).toBe("timeout");
    await i18n.changeLanguage("zh");
    expect(extractErrorMessage(raw)).toBe("超时");
    await i18n.changeLanguage(previous);
  });
});
