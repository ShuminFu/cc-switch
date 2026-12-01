import { describe, expect, it } from "vitest";
import { CommandError, getErrorCode, normalizeInvokeError } from "@/lib/tauri";
import { extractErrorMessage } from "@/utils/errorUtils";
import i18n from "@/i18n";
import de from "@/i18n/locales/de.json";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";

/** Load the real `backendErrors` texts (the test setup uses stub bundles). */
function loadBackendErrors() {
  for (const [lng, bundle] of [
    ["en", en],
    ["de", de],
    ["zh", zh],
  ] as const) {
    i18n.addResourceBundle(
      lng,
      "translation",
      { backendErrors: bundle.backendErrors },
      true,
      true,
    );
  }
}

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

  it("renders coded errors in the UI language (QA-04)", async () => {
    loadBackendErrors();
    const previous = i18n.language;
    const failed = {
      code: "OPERATION_FAILED",
      message: "open_link failed: no browser",
      params: { action: "open_link", detail: "no browser" },
    };
    const notFound = {
      code: "NOT_FOUND",
      message: "provider not found: p1",
      params: { kind: "provider", id: "p1" },
    };
    await i18n.changeLanguage("en");
    expect(String(normalizeInvokeError(failed))).toBe(
      "Opening the link failed: no browser",
    );
    expect(extractErrorMessage(notFound)).toBe("Provider not found: p1");
    await i18n.changeLanguage("de");
    expect(extractErrorMessage(notFound)).toBe("Anbieter nicht gefunden: p1");
    await i18n.changeLanguage("zh");
    expect(
      extractErrorMessage({
        code: "usage.invalidPrice",
        message: "input_cost price is invalid: x - bad",
        params: { label: "input_cost", value: "x", detail: "bad" },
      }),
    ).toBe("input_cost 价格无效：x（bad）");
    // The code is kept, and unknown codes keep the backend message.
    expect(getErrorCode(failed)).toBe("OPERATION_FAILED");
    expect(
      String(normalizeInvokeError({ code: "NEW_CODE", message: "raw" })),
    ).toBe("raw");
    await i18n.changeLanguage(previous);
  });

  it("has a backendErrors entry for every coded error the backend emits", () => {
    loadBackendErrors();
    for (const code of [
      "OPERATION_FAILED",
      "NOT_FOUND",
      "failover.queue_empty",
      "webdav.sync.disabled",
      "launch.dir_not_found",
    ]) {
      expect(i18n.exists(`backendErrors.${code}`), code).toBe(true);
    }
    expect(Object.keys(en.backendErrors)).toContain("actions");
    expect(Object.keys(en.backendErrors)).toContain("kinds");
  });
});
