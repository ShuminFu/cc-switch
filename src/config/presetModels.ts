import type { OpenClawModel } from "@/types";

/**
 * Models that several app presets offer (CCS-212).
 *
 * Hermes, OpenClaw and OpenCode preset templates reference a model by its id
 * and take the display name (and, for OpenClaw, the context window / cost
 * metadata) from here, so a model shared by many vendors is described once.
 * A preset that shows a model differently spells the entry out instead.
 */
export type PresetModelInfo = Omit<OpenClawModel, "id">;

export const PRESET_MODELS: Record<string, PresetModelInfo> = {
  "anthropic/claude-opus-4.8": {
    name: "Claude Opus 4.8",
    contextWindow: 1000000,
    cost: { input: 5, output: 25 },
  },
  "anthropic/claude-sonnet-5": {
    name: "Claude Sonnet 5",
    contextWindow: 1000000,
    cost: { input: 3, output: 15 },
  },
  "ark-code-latest": { name: "Ark Code Latest", contextWindow: 256000 },
  "claude-haiku-4-5": { name: "Claude Haiku 4.5", contextWindow: 200000 },
  "claude-haiku-4-5-20251001": { name: "Claude Haiku 4.5" },
  "claude-opus-4-8": {
    name: "Claude Opus 4.8",
    contextWindow: 1000000,
    cost: { input: 5, output: 25 },
  },
  "claude-sonnet-5": {
    name: "Claude Sonnet 5",
    contextWindow: 1000000,
    cost: { input: 3, output: 15 },
  },
  "deepseek-v4-flash": { name: "DeepSeek V4 Flash" },
  "deepseek-v4-pro": { name: "DeepSeek V4 Pro" },
  "doubao-seed-2-1-pro-260628": { name: "Doubao Seed 2.1 Pro" },
  "glm-5.1": {
    name: "GLM-5.1",
    contextWindow: 128000,
    cost: { input: 0.001, output: 0.001 },
  },
  "google/gemini-3.5-flash": { name: "Gemini 3.5 Flash" },
  "gpt-5.2-codex": { name: "gpt-5.2-codex" },
  "gpt-5.3-codex": { name: "gpt-5.3-codex" },
  "gpt-5.5": { name: "GPT-5.5", contextWindow: 400000 },
  "gpt-5.6-sol": { name: "GPT-5.6 Sol" },
  "KAT-Coder-Pro": { name: "KAT-Coder Pro" },
  "kimi-for-coding": { name: "Kimi For Coding" },
  "kimi-k2.7-code": { name: "Kimi K2.7 Code" },
  "Ling-2.5-1T": { name: "Ling 2.5 1T" },
  "LongCat-2.0": { name: "LongCat 2.0" },
  "mimo-v2.5": { name: "MiMo V2.5" },
  "mimo-v2.5-pro": { name: "MiMo V2.5 Pro" },
  "MiniMax-M2.7": {
    name: "MiniMax M2.7",
    contextWindow: 200000,
    cost: { input: 0.001, output: 0.004 },
  },
  "MiniMaxAI/MiniMax-M2.7": { name: "MiniMax M2.7" },
  "moonshotai/kimi-k2.5": { name: "Kimi K2.5" },
  "openai/gpt-5.2": { name: "GPT-5.2" },
  "openai/gpt-5.3-codex": { name: "GPT-5.3 Codex" },
  "openai/gpt-5.5": { name: "GPT-5.5" },
  "qwen/qwen3-coder-480b": { name: "Qwen3 Coder 480B" },
  "qwen3-coder-plus": { name: "Qwen3 Coder Plus" },
  "qwen3-max": { name: "Qwen3 Max" },
  "step-3.5-flash": { name: "Step 3.5 Flash", contextWindow: 262144 },
  "step-3.5-flash-2603": { name: "Step 3.5 Flash 2603", contextWindow: 262144 },
  "zai-org/glm-5.1": { name: "GLM 5.1" },
  "ZhipuAI/GLM-5.1": { name: "GLM-5.1" },
};

function presetModel(id: string): PresetModelInfo {
  const info = PRESET_MODELS[id];
  if (info === undefined) {
    throw new Error(`Unknown preset model: ${id}`);
  }
  return info;
}

/** Display name of a model from {@link PRESET_MODELS}. */
export function presetModelName(id: string): string {
  return presetModel(id).name;
}

interface NamedModel {
  id: string;
  name?: string;
}

/**
 * A model in a preset template: a bare id, or the entry spelled out. An
 * entry without `name` takes the display name from {@link PRESET_MODELS}.
 */
export type PresetModelRef<M extends NamedModel> =
  | string
  | (Omit<M, "name"> & { name?: string });

/** Expand a {@link PresetModelRef} into an entry with `id` and `name` first. */
export function resolvePresetModel<M extends NamedModel>(
  ref: PresetModelRef<M>,
): M & { name: string } {
  const { id, ...entry }: NamedModel =
    typeof ref === "string" ? { id: ref } : ref;
  // The spread keeps an explicit name and every other field of the entry;
  // TypeScript cannot narrow the spread of a generic entry back to M.
  return {
    id,
    name: entry.name ?? presetModelName(id),
    ...entry,
  } as M & { name: string };
}

/**
 * Like {@link resolvePresetModel}; a bare id also takes the OpenClaw
 * metadata (context window, cost, ...) of the table.
 */
export function resolveOpenClawPresetModel(
  ref: PresetModelRef<OpenClawModel>,
): OpenClawModel {
  return typeof ref === "string"
    ? { id: ref, ...presetModel(ref) }
    : resolvePresetModel<OpenClawModel>(ref);
}
