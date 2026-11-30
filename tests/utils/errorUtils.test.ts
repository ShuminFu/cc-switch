import i18n from "i18next";
import { afterEach, describe, expect, it } from "vitest";
import { CommandError } from "@/lib/tauri";
import {
  extractErrorMessage,
  translateMcpBackendError,
} from "@/utils/errorUtils";

describe("extractErrorMessage", () => {
  const originalLanguage = i18n.language;

  afterEach(async () => {
    await i18n.changeLanguage(originalLanguage);
  });

  it("returns an empty string for falsy input", () => {
    expect(extractErrorMessage(undefined)).toBe("");
    expect(extractErrorMessage(null)).toBe("");
    expect(extractErrorMessage("")).toBe("");
  });

  it("returns strings and Error messages as-is", () => {
    expect(extractErrorMessage("boom")).toBe("boom");
    expect(extractErrorMessage(new Error("bad thing"))).toBe("bad thing");
  });

  it("normalizes structured backend errors into their message", () => {
    expect(
      extractErrorMessage({ code: "provider_not_found", message: "missing" }),
    ).toBe("missing");
  });

  it("picks the UI-language variant of localized command errors", async () => {
    const error = new CommandError("localized", "fallback", {
      zh: "中文错误",
      en: "English error",
    });
    await i18n.changeLanguage("en");
    expect(extractErrorMessage(error)).toBe("English error");
    await i18n.changeLanguage("zh");
    expect(extractErrorMessage(error)).toBe("中文错误");
  });

  it("falls back to the command message when params are not localized", () => {
    expect(
      extractErrorMessage(new CommandError("io", "disk full", { path: "/x" })),
    ).toBe("disk full");
  });

  it("reads message/error/detail fields and nested payloads", () => {
    expect(extractErrorMessage({ error: "from error" })).toBe("from error");
    expect(extractErrorMessage({ detail: "from detail" })).toBe("from detail");
    expect(extractErrorMessage({ payload: "payload text" })).toBe(
      "payload text",
    );
    expect(extractErrorMessage({ payload: { message: "nested" } })).toBe(
      "nested",
    );
  });

  it("returns an empty string when nothing useful is present", () => {
    expect(extractErrorMessage({ message: "   " })).toBe("");
    expect(extractErrorMessage({ payload: { foo: 1 } })).toBe("");
    expect(extractErrorMessage(new Error("  "))).toBe("");
  });
});

describe("translateMcpBackendError", () => {
  const t = (key: string) => `t:${key}`;

  it("ignores plain strings and unknown codes", () => {
    expect(translateMcpBackendError("", t)).toBe("");
    expect(translateMcpBackendError("MCP 服务器 ID 不能为空", t)).toBe("");
    expect(translateMcpBackendError(new CommandError("MESSAGE", "x"), t)).toBe(
      "",
    );
  });

  it.each([
    ["MCP_ID_REQUIRED", "mcp.error.idRequired"],
    ["MCP_SPEC_INVALID", "mcp.error.jsonInvalid"],
    ["MCP_COMMAND_REQUIRED", "mcp.error.commandRequired"],
    ["MCP_URL_REQUIRED", "mcp.wizard.urlRequired"],
    ["MCP_CONFIG_PARSE", "mcp.error.tomlInvalid"],
  ])("maps code %s to %s", (code, key) => {
    expect(
      translateMcpBackendError({ code, message: "m", params: {} }, t),
    ).toBe(`t:${key}`);
  });
});
