import type { ProviderCategory } from "@/types";
import {
  buildCodexSettingsConfig,
  buildGeminiSettingsConfig,
  buildOmoSettingsConfig,
} from "../helpers/buildSettingsConfig";

type CodexInput = Omit<
  Parameters<typeof buildCodexSettingsConfig>[0],
  "category" | "fallback"
>;
type GeminiInput = Omit<
  Parameters<typeof buildGeminiSettingsConfig>[0],
  "fallback"
>;
type OmoInput = Parameters<typeof buildOmoSettingsConfig>[0];

/**
 * Where the current app's settings_config comes from (REF-19: provided by the
 * app's adapter instead of an `appId` dispatch).
 * - `editor`: the JSON editor text (Claude / OpenCode / OpenClaw / Hermes);
 * - `codex` / `gemini`: assembled from the per-field editors;
 * - `omo`: OpenCode OMO / OMO Slim drafts.
 */
export type SettingsConfigSource =
  | { kind: "editor" }
  | ({ kind: "codex" } & CodexInput)
  | ({ kind: "gemini" } & GeminiInput)
  | ({ kind: "omo" } & OmoInput);

/**
 * 选出要保存的 settings_config（REF-19：自 ProviderForm.performSubmit 抽出）。
 * `editorValue` 是 JSON 编辑器里的原文，Codex / Gemini 在 auth / env 无法解析时回退到它。
 */
export function selectSettingsConfig(
  editorValue: string,
  category: ProviderCategory | undefined,
  source: SettingsConfigSource,
): string {
  const fallback = editorValue.trim();
  switch (source.kind) {
    case "codex": {
      const { kind: _kind, ...codex } = source;
      return buildCodexSettingsConfig({ ...codex, category, fallback });
    }
    case "gemini": {
      const { kind: _kind, ...gemini } = source;
      return buildGeminiSettingsConfig({ ...gemini, fallback });
    }
    case "omo": {
      const { kind: _kind, ...omo } = source;
      return buildOmoSettingsConfig(omo);
    }
    case "editor":
      return fallback;
  }
}

/**
 * OpenCode 提交时使用的 providerKey：普通供应商用表单里的值；新建 OMO / OMO Slim
 * 自动生成 `omo-xxxxxxxx` / `omo-slim-xxxxxxxx`，编辑时保留原值（返回 undefined，沿用表单值）。
 */
export function resolveOpencodeProviderKey(input: {
  key: string;
  category: ProviderCategory | undefined;
  isEditMode: boolean;
  randomId?: () => string;
}): string | undefined {
  if (input.category !== "omo" && input.category !== "omo-slim") {
    return input.key;
  }
  if (input.isEditMode) return undefined;
  const prefix = input.category === "omo" ? "omo" : "omo-slim";
  const id = (input.randomId ?? (() => crypto.randomUUID()))();
  return `${prefix}-${id.slice(0, 8)}`;
}
