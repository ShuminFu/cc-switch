import i18n from "i18next";

/**
 * I18N-04: validation messages come from the locale catalogs. They are
 * resolved when validation runs (zod `error` callbacks, thrown errors), so
 * they always follow the current UI language.
 */

/** Friendly JSON syntax error with position information. */
export function jsonSyntaxErrorMessage(error: unknown): string {
  if (!(error instanceof SyntaxError) || !error.message) {
    return i18n.t("validation.jsonInvalid");
  }
  const message = error.message;

  // Chrome/V8: "Unexpected token ... in JSON at position 123"
  const positionMatch = message.match(/at position (\d+)/i);
  if (positionMatch) {
    return i18n.t("validation.jsonInvalidAtPosition", {
      detail: message.split(" in JSON")[0],
      position: Number(positionMatch[1]),
    });
  }

  // Firefox: "JSON.parse: unexpected character at line 1 column 23"
  const lineColumnMatch = message.match(/line (\d+) column (\d+)/i);
  if (lineColumnMatch) {
    return i18n.t("validation.jsonInvalidAtLine", {
      line: Number(lineColumnMatch[1]),
      column: Number(lineColumnMatch[2]),
    });
  }

  return i18n.t("validation.jsonInvalidDetail", {
    detail: message.replace(/^JSON\.parse:\s*/i, ""),
  });
}
