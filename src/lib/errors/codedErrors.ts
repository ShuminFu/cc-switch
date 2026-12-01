// QA-04: user-facing backend errors (`AppError::Coded`) carry a stable code
// and interpolation params; the UI renders `backendErrors.<code>` in its own
// language. See docs/dev/error-codes.md.
import i18n from "i18next";

const NS = "backendErrors";

/** Translate a param that names a sub-key (`action` / `kind`), if known. */
function label(group: "actions" | "kinds", value: unknown): unknown {
  if (typeof value !== "string") return value;
  const key = `${NS}.${group}.${value}`;
  return i18n.exists(key) ? i18n.t(key) : value;
}

/**
 * Text of a coded backend error in the UI language, or undefined when the
 * code has no `backendErrors.<code>` translation (the caller then shows the
 * backend's English message).
 */
export function translateErrorCode(
  code: string,
  params: Record<string, unknown> = {},
): string | undefined {
  const key = `${NS}.${code}`;
  if (!i18n.isInitialized || !i18n.exists(key)) return undefined;
  const text = i18n.t(key, {
    ...params,
    action: label("actions", params.action),
    kind: label("kinds", params.kind),
  });
  return typeof text === "string" && text !== key ? text : undefined;
}
