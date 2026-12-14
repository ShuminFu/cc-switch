import type { SettingsFormState } from "./useSettingsForm";

/**
 * Every per-app config directory override in SettingsFormState.
 *
 * Sanitization (form seed/reset, autosave and manual save) and the
 * "directory changed → re-sync live configs" check are all derived from this
 * table, so a new app only needs an entry here (and in
 * useDirectorySettings' app-to-field map).
 */
export const APP_CONFIG_DIR_FIELDS = [
  "claudeConfigDir",
  "codexConfigDir",
  "geminiConfigDir",
  "grokConfigDir",
  "opencodeConfigDir",
  "openclawConfigDir",
  "hermesConfigDir",
] as const satisfies readonly (keyof SettingsFormState)[];

export type AppConfigDirField = (typeof APP_CONFIG_DIR_FIELDS)[number];

export type AppConfigDirValues = Record<AppConfigDirField, string | undefined>;

export const sanitizeConfigDir = (
  value?: string | null,
): string | undefined => {
  if (!value) return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
};

/** Trimmed copy of every app config dir field; blank values become undefined. */
export const sanitizeAppConfigDirs = (
  source?: Partial<Record<AppConfigDirField, string | null>> | null,
): AppConfigDirValues =>
  Object.fromEntries(
    APP_CONFIG_DIR_FIELDS.map((field) => [
      field,
      sanitizeConfigDir(source?.[field]),
    ]),
  ) as AppConfigDirValues;

/** True when any sanitized app config dir differs between the two sources. */
export const hasAppConfigDirChanged = (
  next?: Partial<Record<AppConfigDirField, string | null>> | null,
  previous?: Partial<Record<AppConfigDirField, string | null>> | null,
): boolean => {
  const a = sanitizeAppConfigDirs(next);
  const b = sanitizeAppConfigDirs(previous);
  return APP_CONFIG_DIR_FIELDS.some((field) => a[field] !== b[field]);
};
