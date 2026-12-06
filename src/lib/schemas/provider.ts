import i18n from "i18next";
import { z } from "zod";

/**
 * 解析 JSON 语法错误，提取位置信息
 */
function parseJsonError(error: unknown): string {
  if (!(error instanceof SyntaxError)) {
    return i18n.t("providerForm.validation.jsonInvalid");
  }

  const message = error.message;

  // 提取位置信息：Chrome/V8: "Unexpected token ... in JSON at position 123"
  const positionMatch = message.match(/at position (\d+)/i);
  if (positionMatch) {
    return i18n.t("providerForm.validation.jsonInvalidAtPosition", {
      detail: message.split(" in JSON")[0],
      position: parseInt(positionMatch[1], 10),
    });
  }

  // Firefox: "JSON.parse: unexpected character at line 1 column 23"
  const lineColumnMatch = message.match(/line (\d+) column (\d+)/i);
  if (lineColumnMatch) {
    return i18n.t("providerForm.validation.jsonInvalidAtLine", {
      line: lineColumnMatch[1],
      column: lineColumnMatch[2],
    });
  }

  return i18n.t("providerForm.validation.jsonInvalidDetail", {
    detail: message.replace(/^JSON\.parse:\s*/i, ""),
  });
}

// Messages are resolved when the schema runs, so they follow the current UI
// language without rebuilding the schema.
export const providerSchema = z.object({
  name: z.string(), // 必填校验移至 handleSubmit 中用 toast 提示
  websiteUrl: z
    .string()
    .url({ error: () => i18n.t("providerForm.validation.invalidUrl") })
    .optional()
    .or(z.literal("")),
  notes: z.string().optional(),
  settingsConfig: z
    .string()
    .min(1, {
      error: () => i18n.t("providerForm.validation.configRequired"),
    })
    .superRefine((value, ctx) => {
      try {
        JSON.parse(value);
      } catch (error) {
        ctx.addIssue({
          code: z.ZodIssueCode.custom,
          message: parseJsonError(error),
        });
      }
    }),
  // 图标配置
  icon: z.string().optional(),
  iconColor: z.string().optional(),
});

export type ProviderFormData = z.infer<typeof providerSchema>;
