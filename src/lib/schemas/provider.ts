import { z } from "zod";
import i18n from "i18next";
import { jsonSyntaxErrorMessage } from "./messages";

export const providerSchema = z.object({
  name: z.string(), // 必填校验移至 handleSubmit 中用 toast 提示
  websiteUrl: z
    .string()
    .url({ error: () => i18n.t("validation.urlInvalid") })
    .optional()
    .or(z.literal("")),
  notes: z.string().optional(),
  settingsConfig: z
    .string()
    .min(1, { error: () => i18n.t("validation.configRequired") })
    .superRefine((value, ctx) => {
      try {
        JSON.parse(value);
      } catch (error) {
        ctx.addIssue({
          code: z.ZodIssueCode.custom,
          message: jsonSyntaxErrorMessage(error),
        });
      }
    }),
  // 图标配置
  icon: z.string().optional(),
  iconColor: z.string().optional(),
});

export type ProviderFormData = z.infer<typeof providerSchema>;
