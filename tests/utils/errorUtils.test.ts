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

  it("returns an empty string for empty or unknown messages", () => {
    expect(translateMcpBackendError("", t)).toBe("");
    expect(translateMcpBackendError("something else", t)).toBe("");
  });

  it.each([
    ["MCP 服务器 ID 不能为空", "mcp.error.idRequired"],
    ["MCP 服务器定义必须为 JSON 对象", "mcp.error.jsonInvalid"],
    ["MCP 服务器 type 必须是 stdio/http/sse", "mcp.error.jsonInvalid"],
    ["stdio 类型的 MCP 服务器缺少 command 字段", "mcp.error.commandRequired"],
    ["sse 类型的 MCP 服务器缺少 url 字段", "mcp.wizard.urlRequired"],
    ["URL 不能为空", "mcp.wizard.urlRequired"],
    ["解析 config.toml 失败: line 3", "mcp.error.tomlInvalid"],
    ["序列化 config.toml 失败", "mcp.error.tomlInvalid"],
  ])("maps %s to %s", (message, key) => {
    expect(translateMcpBackendError(message, t)).toBe(`t:${key}`);
  });
});
