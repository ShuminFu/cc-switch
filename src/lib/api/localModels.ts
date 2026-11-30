import { commands } from "@/types/generated/commands";
import type { LocalRuntime } from "@/types/generated/LocalRuntime";
import type { LocalServer } from "@/types/generated/LocalServer";

export type { LocalRuntime, LocalServer };

/** Apps that can use a local model server (PL-07). */
export const LOCAL_MODEL_APPS = ["claude", "codex"] as const;

/** PL-07: Ollama / LM Studio / llama.cpp discovery and one-click providers. */
export const localModelsApi = {
  /** Servers on the default ports (bounded to 200 ms on the backend). */
  discover: () => commands.discoverLocalModels(),
  /** Zero-cost health probe (lists models, runs none). */
  probe: (runtime: LocalRuntime, baseUrl: string) =>
    commands.probeLocalModelServer(runtime, baseUrl),
  addProvider: (
    app: string,
    runtime: LocalRuntime,
    baseUrl: string,
    model: string,
  ) => commands.addLocalModelProvider(app, runtime, baseUrl, model),
};
