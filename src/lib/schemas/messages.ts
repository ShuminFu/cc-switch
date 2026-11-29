import i18n from "i18next";

/**
 * Localized validation messages (FE-07). Called from zod refinements at
 * validation time, so the message follows the current UI language.
 */
export const vt = (key: string, options?: Record<string, unknown>): string =>
  i18n.t(key, options);

/** Human-friendly description of a JSON.parse failure. */
export function parseJsonError(error: unknown): string {
  if (!(error instanceof SyntaxError)) {
    return vt("validation.jsonInvalid");
  }
  const message = error.message || "";

  // Chrome/V8: "Unexpected token ... in JSON at position 123"
  const positionMatch = message.match(/at position (\d+)/i);
  if (positionMatch) {
    return vt("validation.jsonInvalidAt", {
      position: parseInt(positionMatch[1], 10),
    });
  }

  // Firefox: "JSON.parse: unexpected character at line 1 column 23"
  const lineColumnMatch = message.match(/line (\d+) column (\d+)/i);
  if (lineColumnMatch) {
    return vt("validation.jsonInvalidLineColumn", {
      line: lineColumnMatch[1],
      column: lineColumnMatch[2],
    });
  }

  return vt("validation.jsonInvalidDetail", {
    detail: message.replace(/^JSON\.parse:\s*/i, ""),
  });
}
