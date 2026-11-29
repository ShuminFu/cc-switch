import { z } from "zod";
import type { TFunction } from "i18next";

/**
 * 解析 JSON 语法错误，提取位置信息
 */
function parseJsonError(error: unknown, t: TFunction): string {
  if (!(error instanceof SyntaxError)) {
    return t("providerForm.validation.jsonInvalid");
  }

  const message = error.message;

  // 提取位置信息：Chrome/V8: "Unexpected token ... in JSON at position 123"
  const positionMatch = message.match(/at position (\d+)/i);
  if (positionMatch) {
    const position = parseInt(positionMatch[1], 10);
    return t("providerForm.validation.jsonErrorAtPosition", {
      detail: message.split(" in JSON")[0],
      position,
    });
  }

  // Firefox: "JSON.parse: unexpected character at line 1 column 23"
  const lineColumnMatch = message.match(/line (\d+) column (\d+)/i);
  if (lineColumnMatch) {
    return t("providerForm.validation.jsonErrorAtLineColumn", {
      line: lineColumnMatch[1],
      column: lineColumnMatch[2],
    });
  }

  // 通用情况：保留原始错误信息
  return t("providerForm.validation.jsonErrorDetail", {
    detail: message.replace(/^JSON\.parse:\s*/i, ""),
  });
}

/**
 * Provider 表单 schema（CCS-124 / CCS-128）：
 * - 名称必填（去除首尾空白后非空）
 * - settingsConfig 必须是可解析的 JSON 对象（拒绝 null / 数组 / 原始值）
 * - 所有提示信息均走 i18n
 */
export function createProviderSchema(t: TFunction) {
  return z.object({
    name: z.string().refine((value) => value.trim().length > 0, {
      message: t("providerForm.fillSupplierName"),
    }),
    websiteUrl: z
      .string()
      .url(t("providerForm.validation.invalidUrl"))
      .optional()
      .or(z.literal("")),
    notes: z.string().optional(),
    settingsConfig: z
      .string()
      .min(1, t("providerForm.validation.configRequired"))
      .superRefine((value, ctx) => {
        let parsed: unknown;
        try {
          parsed = JSON.parse(value);
        } catch (error) {
          ctx.addIssue({
            code: z.ZodIssueCode.custom,
            message: parseJsonError(error, t),
          });
          return;
        }
        const result = z.record(z.string(), z.unknown()).safeParse(parsed);
        if (!result.success || Array.isArray(parsed)) {
          ctx.addIssue({
            code: z.ZodIssueCode.custom,
            message: t("providerForm.validation.configMustBeObject"),
          });
        }
      }),
    // 图标配置
    icon: z.string().optional(),
    iconColor: z.string().optional(),
  });
}

export type ProviderFormData = z.infer<ReturnType<typeof createProviderSchema>>;
