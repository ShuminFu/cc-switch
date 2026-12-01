// I18N-04: validation messages come from the catalogs in the UI language;
// the checker rejects CJK literals planted in .ts modules.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import ja from "@/i18n/locales/ja.json";
import en from "@/i18n/locales/en.json";
import { providerSchema } from "@/lib/schemas/provider";
import { mcpServerSchema } from "@/lib/schemas/mcp";
import { tomlToMcpServer } from "@/utils/tomlUtils";
import { isTransientUsageError } from "@/lib/query/queries";
import { GrokBuildProviderForm } from "@/components/providers/forms/GrokBuildProviderForm";
import {
  check,
  findCjkLiterals,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/check-i18n-fallbacks.mjs";

describe("validation messages in the UI language (I18N-04)", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("ja", "translation", ja, true, true);
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("ja");
  });
  afterAll(async () => {
    await i18n.changeLanguage("zh");
    i18n.removeResourceBundle("ja", "translation");
    i18n.removeResourceBundle("en", "translation");
    i18n.addResourceBundle("en", "translation", {});
  });

  it("zod schemas report ja messages under ja", () => {
    const result = providerSchema.safeParse({
      name: "x",
      websiteUrl: "not a url",
      settingsConfig: "",
    });
    expect(result.success).toBe(false);
    const messages = result.error!.issues.map((i) => i.message);
    expect(messages).toContain(ja.validation.urlInvalid);
    expect(messages).toContain(ja.validation.configRequired);

    const mcp = mcpServerSchema.safeParse({ id: "", server: {} });
    expect(mcp.error!.issues.map((i) => i.message)).toEqual(
      expect.arrayContaining([
        ja.validation.serverIdRequired,
        ja.validation.commandRequired,
      ]),
    );
    expect(() => tomlToMcpServer("")).toThrow(ja.validation.tomlEmpty);
  });

  it("follows a language switch without reloading the schema", async () => {
    await i18n.changeLanguage("en");
    const result = providerSchema.safeParse({
      name: "x",
      settingsConfig: "{oops",
    });
    expect(result.error!.issues[0].message).toMatch(/^Invalid JSON/);
    await i18n.changeLanguage("ja");
  });

  it("the provider form shows the ja validation message", async () => {
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );
    fireEvent.change(screen.getByLabelText(ja.provider.websiteUrl), {
      target: { value: "not a url" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(screen.getByText(ja.validation.urlInvalid)).toBeInTheDocument(),
    );
  });
});

describe("CJK literal check for .ts modules (I18N-04)", () => {
  const reasons = (src: string) =>
    findCjkLiterals(src).map((f: { reason: string }) => f.reason);

  it("flags a planted user-facing string", () => {
    expect(reasons(`export const msg = "保存失败";`)).toEqual([
      "CJK literal in .ts",
    ]);
    expect(reasons("throw new Error(`第 ${n} 行错误`);")).toEqual([
      "CJK literal in .ts",
    ]);
    expect(reasons(`z.string().min(1, "请填写");`)).toEqual([
      "CJK literal in .ts",
    ]);
  });

  it("ignores log calls, comments and marked literals", () => {
    expect(reasons(`logger.warn("迁移失败", e);`)).toEqual([]);
    expect(reasons(`// 中文注释\nconst a = "ok";`)).toEqual([]);
    expect(
      reasons(`// i18n-allow-cjk: backend marker\nconst m = ["请求失败"];`),
    ).toEqual([]);
  });

  it("src/ has no unmarked CJK literals in .ts modules", () => {
    expect(check()).toEqual([]);
  });
});

describe("usage error classification (I18N-04)", () => {
  it("prefers an error code over text", () => {
    expect(
      isTransientUsageError({
        success: false,
        error: "anything",
        errorCode: "network",
      }),
    ).toBe(true);
    expect(
      isTransientUsageError({
        success: false,
        error: "Request failed: x",
        errorCode: "http_client",
      }),
    ).toBe(false);
  });

  it("recognises network failures in every backend language", () => {
    for (const error of [
      "Request failed: timeout",
      "请求失败: timeout",
      "請求失敗：timeout",
      "リクエストに失敗しました: timeout",
      "レスポンスの読み込みに失敗しました: eof",
    ]) {
      expect(isTransientUsageError({ success: false, error })).toBe(true);
    }
  });
});
