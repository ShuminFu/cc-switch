import { z } from "zod";
import i18n from "i18next";
import { jsonSyntaxErrorMessage } from "./messages";
import { validateToml, tomlToMcpServer } from "@/utils/tomlUtils";

/**
 * 通用的 JSON 配置文本校验：
 * - 非空
 * - 可解析且为对象（非数组）
 */
export const jsonConfigSchema = z
  .string()
  .min(1, { error: () => i18n.t("validation.configRequired") })
  .superRefine((value, ctx) => {
    try {
      const obj = JSON.parse(value);
      if (!obj || typeof obj !== "object" || Array.isArray(obj)) {
        ctx.addIssue({
          code: z.ZodIssueCode.custom,
          message: i18n.t("validation.configMustBeObject"),
        });
      }
    } catch (e) {
      ctx.addIssue({
        code: z.ZodIssueCode.custom,
        message: jsonSyntaxErrorMessage(e),
      });
    }
  });

/**
 * 通用的 TOML 配置文本校验：
 * - 允许为空（由上层业务决定是否必填）
 * - 语法与结构有效
 * - 针对 stdio/http/sse 的必填字段（command/url）进行提示
 */
export const tomlConfigSchema = z.string().superRefine((value, ctx) => {
  const err = validateToml(value);
  if (err) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message: i18n.t("validation.tomlInvalid", { detail: err }),
    });
    return;
  }

  if (!value.trim()) return;

  try {
    const server = tomlToMcpServer(value);
    if (server.type === "stdio" && !server.command?.trim()) {
      ctx.addIssue({
        code: z.ZodIssueCode.custom,
        message: i18n.t("validation.commandRequired"),
      });
    }
    if (
      (server.type === "http" || server.type === "sse") &&
      !server.url?.trim()
    ) {
      ctx.addIssue({
        code: z.ZodIssueCode.custom,
        message: i18n.t("validation.urlRequiredForType", { type: server.type }),
      });
    }
  } catch (e: unknown) {
    ctx.addIssue({
      code: z.ZodIssueCode.custom,
      message:
        (e instanceof Error && e.message) ||
        i18n.t("validation.tomlParseFailed"),
    });
  }
});
