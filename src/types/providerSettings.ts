import type {
  ClaudeSettings,
  CodexSettings,
  GeminiSettings,
  GrokBuildSettings,
  HermesSettings,
  OpenClawProviderConfig,
  OpenCodeProviderConfig,
} from "@/lib/api/bindings/provider_settings";

/**
 * 各应用 `settingsConfig` 的类型（REF-24，由 Rust 的 *SettingsShape 生成）。
 * 存储层仍是任意 JSON，未列出的字段原样保留。
 */
export type ProviderSettingsByApp = {
  claude: ClaudeSettings;
  codex: CodexSettings;
  gemini: GeminiSettings;
  grokbuild: GrokBuildSettings;
  opencode: OpenCodeProviderConfig;
  openclaw: OpenClawProviderConfig;
  hermes: HermesSettings;
};

/**
 * `Provider.settingsConfig` 的存储类型：任意 JSON 对象。值为 `unknown`，
 * 所以读取必须经过 `settingsOf(config, app)` 或其他收窄，不能直接点出字段。
 */
export type ProviderSettingsJson = { [key: string]: unknown };

export type ProviderSettingsFor<A extends keyof ProviderSettingsByApp> =
  ProviderSettingsByApp[A] & { [key: string]: unknown };

/** 以指定应用的形状读取 `settingsConfig`，替代 `as any` 访问 */
export const settingsOf = <A extends keyof ProviderSettingsByApp>(
  settingsConfig: unknown,
  _app: A,
): ProviderSettingsFor<A> =>
  (settingsConfig && typeof settingsConfig === "object"
    ? settingsConfig
    : {}) as ProviderSettingsFor<A>;

/**
 * 读取任意 JSON 值上的字段：非普通对象（含数组、null）时返回 `undefined`。
 * 用于 `JsonValue` 类型的嵌套字段（如 Codex `auth`、Gemini `config`）。
 */
export const jsonField = (value: unknown, key: string): unknown =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)[key]
    : undefined;

/**
 * Generated map fields (`HashMap<String, V>` in Rust) are typed
 * `Partial<Record<string, V>>`, since a lookup may miss. Form state keeps a
 * plain `Record<string, V>`; this converts at that boundary. JSON never holds
 * `undefined`, so for parsed settings this is a plain shallow copy.
 */
export const toRecord = <V>(
  map: Partial<Record<string, V>> | null | undefined,
): Record<string, V> => {
  const out: Record<string, V> = {};
  for (const [key, value] of Object.entries(map ?? {})) {
    if (value !== undefined) out[key] = value;
  }
  return out;
};
