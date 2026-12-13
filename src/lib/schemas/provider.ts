import i18n from "i18next";
import { z } from "zod";

type Translate = (key: string, options?: Record<string, unknown>) => string;

// Messages are produced at validation time (not module load) so they follow
// the current UI language.
const translate: Translate = (key, options) =>
  String(i18n.t(key, options as never));

/**
 * Offset of the first JSON syntax error in `text` (or -1 if it parses).
 * Engines such as current V8 ("Unexpected token '}', ... is not valid JSON")
 * and WebKit do not always report a location, so we find it ourselves.
 */
export function findJsonErrorOffset(text: string): number {
  let i = 0;
  const ws = () => {
    while (i < text.length && " \t\n\r".includes(text[i])) i++;
  };
  const fail = (): never => {
    throw i;
  };
  const literal = (word: string) => {
    if (text.startsWith(word, i)) i += word.length;
    else fail();
  };
  const str = () => {
    i++; // opening quote
    while (i < text.length && text[i] !== '"') {
      if (text[i] < " ") fail();
      if (text[i] === "\\") {
        i++;
        if (text[i] === "u") {
          if (!/^[0-9a-fA-F]{4}$/.test(text.slice(i + 1, i + 5))) fail();
          i += 4;
        } else if (!'"\\/bfnrt'.includes(text[i] ?? "")) fail();
      }
      i++;
    }
    if (text[i] !== '"') fail();
    i++;
  };
  const num = () => {
    const m = /^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/.exec(text.slice(i));
    if (!m) fail();
    else i += m[0].length;
  };
  const value = (): void => {
    ws();
    const c = text[i];
    if (c === "{") {
      i++;
      ws();
      if (text[i] === "}") {
        i++;
        return;
      }
      for (;;) {
        ws();
        if (text[i] !== '"') fail();
        str();
        ws();
        if (text[i] !== ":") fail();
        i++;
        value();
        ws();
        if (text[i] === ",") i++;
        else if (text[i] === "}") {
          i++;
          return;
        } else fail();
      }
    }
    if (c === "[") {
      i++;
      ws();
      if (text[i] === "]") {
        i++;
        return;
      }
      for (;;) {
        value();
        ws();
        if (text[i] === ",") i++;
        else if (text[i] === "]") {
          i++;
          return;
        } else fail();
      }
    }
    if (c === '"') return str();
    if (c === "t") return literal("true");
    if (c === "f") return literal("false");
    if (c === "n") return literal("null");
    return num();
  };
  try {
    value();
    ws();
    return i < text.length ? i : -1;
  } catch (offset) {
    return typeof offset === "number" ? offset : 0;
  }
}

/**
 * 解析 JSON 语法错误，提取位置信息（本地化，保留行/列或位置）
 * `source` lets us compute line/column when the engine message has none.
 */
export function formatJsonError(
  error: unknown,
  t: Translate = translate,
  source?: string,
): string {
  if (!(error instanceof SyntaxError)) {
    return t("providerForm.validation.jsonInvalid", {
      defaultValue: "Config JSON format error",
    });
  }

  const message = error.message;

  // Chrome/V8: "Unexpected token ... in JSON at position 123"
  const positionMatch = message.match(/at position (\d+)/i);
  if (positionMatch) {
    return t("providerForm.validation.jsonErrorAtPosition", {
      detail: message.split(" in JSON")[0],
      position: parseInt(positionMatch[1], 10),
      defaultValue: "JSON format error: {{detail}} (position {{position}})",
    });
  }

  // Firefox: "JSON.parse: unexpected character at line 1 column 23"
  const lineColumnMatch = message.match(/line (\d+) column (\d+)/i);
  if (lineColumnMatch) {
    return t("providerForm.validation.jsonErrorAtLineColumn", {
      line: lineColumnMatch[1],
      column: lineColumnMatch[2],
      defaultValue: "JSON format error: line {{line}}, column {{column}}",
    });
  }

  const detail = message
    .replace(/^JSON\.parse:\s*/i, "")
    // V8 echoes the whole input ("…, "<text>" is not valid JSON"); drop it.
    .replace(/,\s*"[\s\S]*" is not valid JSON$/, "");
  const offset = source === undefined ? -1 : findJsonErrorOffset(source);
  if (source !== undefined && offset >= 0) {
    const before = source.slice(0, offset).split("\n");
    return t("providerForm.validation.jsonErrorDetailAtLineColumn", {
      detail,
      line: before.length,
      column: before[before.length - 1].length + 1,
      defaultValue:
        "JSON format error: {{detail}} (line {{line}}, column {{column}})",
    });
  }
  return t("providerForm.validation.jsonErrorDetail", {
    detail,
    defaultValue: "JSON format error: {{detail}}",
  });
}

const isValidUrl = (value: string): boolean => {
  try {
    new URL(value);
    return true;
  } catch {
    return false;
  }
};

export const providerSchema = z.object({
  name: z.string(), // 必填校验移至 handleSubmit 中用 toast 提示
  websiteUrl: z
    .string()
    .optional()
    .superRefine((value, ctx) => {
      if (!value || isValidUrl(value)) return;
      ctx.addIssue({
        code: "custom",
        message: translate("providerForm.validation.invalidUrl", {
          defaultValue: "Please enter a valid URL",
        }),
      });
    }),
  notes: z.string().optional(),
  settingsConfig: z.string().superRefine((value, ctx) => {
    if (value.length === 0) {
      ctx.addIssue({
        code: "custom",
        message: translate("providerForm.fillConfigContent", {
          defaultValue: "Please fill in configuration content",
        }),
      });
      return;
    }
    try {
      JSON.parse(value);
    } catch (error) {
      ctx.addIssue({
        code: "custom",
        message: formatJsonError(error, translate, value),
      });
    }
  }),
  // 图标配置
  icon: z.string().optional(),
  iconColor: z.string().optional(),
});

export type ProviderFormData = z.infer<typeof providerSchema>;
