import type { Settings } from "@/types";

/**
 * 各应用配置目录覆盖的单一事实来源。
 *
 * 设置的清洗（sanitize）、保存与「目录变化后重新同步 live 配置」都遍历这里的映射；
 * 新增一个应用目录只需在此处加一项。
 *
 * 注意：本模块刻意不放在 hooks 目录下——useSettings 的测试会整体 mock
 * useDirectorySettings / useSettingsForm，若常量从那里导出，在测试中会变成 undefined。
 */
export type AppDirectoryKey =
  | "claude"
  | "codex"
  | "gemini"
  | "grokbuild"
  | "opencode"
  | "openclaw"
  | "hermes";

export const DIRECTORY_KEY_TO_SETTINGS_FIELD = {
  claude: "claudeConfigDir",
  codex: "codexConfigDir",
  gemini: "geminiConfigDir",
  grokbuild: "grokConfigDir",
  opencode: "opencodeConfigDir",
  openclaw: "openclawConfigDir",
  hermes: "hermesConfigDir",
} as const satisfies Record<AppDirectoryKey, keyof Settings>;

export type ConfigDirField =
  (typeof DIRECTORY_KEY_TO_SETTINGS_FIELD)[AppDirectoryKey];

export const CONFIG_DIR_FIELDS: readonly ConfigDirField[] = Object.values(
  DIRECTORY_KEY_TO_SETTINGS_FIELD,
);

type ConfigDirValues = Partial<Record<ConfigDirField, string | null>>;

/** 去除首尾空白；空字符串 / 纯空白 / null 统一视为「未设置」（undefined）。 */
export const sanitizeDir = (value?: string | null): string | undefined => {
  if (!value) return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
};

/** 返回一个副本，其中所有应用配置目录字段都已 sanitize。 */
export const sanitizeConfigDirs = <T extends ConfigDirValues>(
  settings: T,
): T => {
  const next = { ...settings };
  for (const field of CONFIG_DIR_FIELDS) {
    next[field] = sanitizeDir(settings[field]) as T[ConfigDirField];
  }
  return next;
};

/** 任一应用配置目录（sanitize 后比较）发生变化即返回 true。 */
export const haveConfigDirsChanged = (
  next: ConfigDirValues | null | undefined,
  previous: ConfigDirValues | null | undefined,
): boolean =>
  CONFIG_DIR_FIELDS.some(
    (field) => sanitizeDir(next?.[field]) !== sanitizeDir(previous?.[field]),
  );

/** 以目录 key（claude/codex/...）为索引的 sanitize 后目录覆盖值。 */
export const getDirectoryOverrides = (
  settings: ConfigDirValues | null | undefined,
): Record<AppDirectoryKey, string | undefined> => {
  const overrides = {} as Record<AppDirectoryKey, string | undefined>;
  for (const key of Object.keys(
    DIRECTORY_KEY_TO_SETTINGS_FIELD,
  ) as AppDirectoryKey[]) {
    overrides[key] = sanitizeDir(
      settings?.[DIRECTORY_KEY_TO_SETTINGS_FIELD[key]],
    );
  }
  return overrides;
};
