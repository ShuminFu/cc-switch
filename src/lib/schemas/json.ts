import i18n from "i18next";

/**
 * 将 JSON.parse 抛出的语法错误转换为本地化提示，尽量保留位置信息。
 *
 * 原先 provider/common 两个 schema 各自实现了一份，并把浏览器的英文报错硬编码替换成中文；
 * 现在统一走 i18n，跟随界面语言。
 */
export function parseJsonError(error: unknown): string {
  if (!(error instanceof SyntaxError)) {
    return i18n.t("validation.jsonInvalid");
  }

  const message = error.message || "";

  // Chrome/V8: "Unexpected token ... in JSON at position 123"
  const positionMatch = message.match(/at position (\d+)/i);
  if (positionMatch) {
    return i18n.t("validation.jsonInvalidAt", {
      detail: message.split(" in JSON")[0],
      position: parseInt(positionMatch[1], 10),
    });
  }

  // Firefox: "JSON.parse: unexpected character at line 1 column 23"
  const lineColumnMatch = message.match(/line (\d+) column (\d+)/i);
  if (lineColumnMatch) {
    return i18n.t("validation.jsonInvalidLineCol", {
      line: lineColumnMatch[1],
      column: lineColumnMatch[2],
    });
  }

  return i18n.t("validation.jsonInvalidDetail", {
    detail: message.replace(/^JSON\.parse:\s*/i, ""),
  });
}
