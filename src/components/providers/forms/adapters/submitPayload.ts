import type { AppId } from "@/lib/api";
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
type OmoInput = Omit<Parameters<typeof buildOmoSettingsConfig>[0], "category">;

/**
 * 各应用表单状态里与 settings_config 相关的部分。只有当前应用对应的那一项会被读取，
 * 因此调用方可以把所有应用的当前值一起传入（与原先 performSubmit 的行为一致）。
 */
export interface SettingsConfigSources {
  /** 通用 JSON 编辑器里的原文（Claude / OpenCode / OpenClaw / Hermes 等直接使用） */
  fallback: string;
  codex: CodexInput;
  gemini: GeminiInput;
  omo: OmoInput;
}

/**
 * 按应用选出要保存的 settings_config（REF-19：自 ProviderForm.performSubmit 抽出）。
 * Codex / Gemini 由各自的分字段编辑器拼装；OpenCode 的 OMO / OMO Slim 由草稿拼装；
 * 其余应用直接使用 JSON 编辑器的内容。
 */
export function selectSettingsConfig(
  appId: AppId,
  category: ProviderCategory | undefined,
  sources: SettingsConfigSources,
): string {
  const fallback = sources.fallback.trim();
  if (appId === "codex") {
    return buildCodexSettingsConfig({ ...sources.codex, category, fallback });
  }
  if (appId === "gemini") {
    return buildGeminiSettingsConfig({ ...sources.gemini, fallback });
  }
  if (appId === "opencode" && (category === "omo" || category === "omo-slim")) {
    return buildOmoSettingsConfig({ ...sources.omo, category });
  }
  return fallback;
}

/**
 * 累加模式应用提交时使用的 providerKey；其它应用返回 undefined（不设置）。
 * 新建 OMO / OMO Slim 供应商自动生成 `omo-xxxxxxxx` / `omo-slim-xxxxxxxx`，
 * 编辑时保留原值（返回 undefined，沿用表单值）。
 */
export function resolveSubmitProviderKey(
  appId: AppId,
  input: {
    category: ProviderCategory | undefined;
    isEditMode: boolean;
    keys: { opencode: string; openclaw: string; hermes: string };
    randomId?: () => string;
  },
): string | undefined {
  const isOmo = input.category === "omo" || input.category === "omo-slim";
  if (appId === "opencode") {
    if (!isOmo) return input.keys.opencode;
    if (input.isEditMode) return undefined;
    const prefix = input.category === "omo" ? "omo" : "omo-slim";
    const id = (input.randomId ?? (() => crypto.randomUUID()))();
    return `${prefix}-${id.slice(0, 8)}`;
  }
  if (appId === "openclaw") return input.keys.openclaw;
  if (appId === "hermes") return input.keys.hermes;
  return undefined;
}
