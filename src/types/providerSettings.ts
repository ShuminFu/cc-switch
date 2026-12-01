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
