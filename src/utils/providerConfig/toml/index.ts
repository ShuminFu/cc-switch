// Codex `config.toml` text helpers. These edit TOML line-by-line so comments
// and key order survive; smol-toml is only used for read-only lookups.
//
// Split by concern (NX-09); this barrel keeps the public API unchanged.

export { hasTomlCommonConfigSnippet } from "./core";
export {
  isCodexChatWireApi,
  isCodexAnthropicWireApi,
  codexApiFormatFromWireApi,
  extractCodexWireApi,
  setCodexWireApi,
} from "./wireApi";
export {
  isCodexGoalModeEnabled,
  setCodexGoalMode,
  isCodexRemoteCompactionEnabled,
  setCodexRemoteCompaction,
} from "./features";
export {
  extractCodexBaseUrl,
  extractCodexExperimentalBearerToken,
  updateCodexExperimentalBearerToken,
  getCodexBaseUrl,
  setCodexBaseUrl,
} from "./baseUrl";
export {
  extractCodexModelName,
  setCodexModelName,
  extractCodexTopLevelInt,
  setCodexTopLevelInt,
  removeCodexTopLevelField,
} from "./model";
