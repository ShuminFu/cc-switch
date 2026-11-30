import { invoke } from "@tauri-apps/api/core";

/**
 * REF-17: format-preserving Codex `config.toml` reads and edits, done in the
 * backend with `toml_edit` (comments, ordering and quoting survive).
 * Invalid TOML rejects, so callers can keep the user's text unchanged.
 */
export interface CodexTomlFields {
  wireApi?: string | null;
  baseUrl?: string | null;
  model?: string | null;
  experimentalBearerToken?: string | null;
  goalMode: boolean;
  remoteCompaction: boolean;
  modelContextWindow?: number | null;
  modelAutoCompactTokenLimit?: number | null;
}

export type CodexTomlIntField =
  | "model_context_window"
  | "model_auto_compact_token_limit";

export type CodexTomlEdit =
  | { op: "setBaseUrl"; value: string }
  | { op: "setWireApi"; value: string }
  | { op: "setModel"; value: string }
  | { op: "setBearerToken"; value: string }
  | { op: "setGoalMode"; enabled: boolean }
  | { op: "setRemoteCompaction"; enabled: boolean; fallbackName?: string }
  | { op: "setTopLevelInt"; field: CodexTomlIntField; value: number | null }
  | { op: "removeTopLevelField"; field: CodexTomlIntField | "model" };

export const codexTomlApi = {
  inspect(configText: string): Promise<CodexTomlFields> {
    return invoke("codex_toml_inspect", { configText });
  },

  edit(configText: string, edits: CodexTomlEdit[]): Promise<string> {
    return invoke("codex_toml_edit", { configText, edits });
  },
};
