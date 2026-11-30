// Provider config helpers (CCS-615): split into providerConfig/json,
// providerConfig/toml and providerConfig/codex. This barrel keeps the
// original import path and public API.
export {
  type UpdateCommonConfigResult,
  validateJsonConfig,
  updateCommonConfigSnippet,
  hasCommonConfigSnippet,
} from "./providerConfig/json/commonConfig";
export {
  getApiKeyFromConfig,
  applyTemplateValues,
  hasApiKeyField,
  setApiKeyInConfig,
} from "./providerConfig/json/apiKey";
export { hasTomlCommonConfigSnippet } from "./providerConfig/toml/commonConfig";
export {
  isCodexChatWireApi,
  isCodexAnthropicWireApi,
  codexApiFormatFromWireApi,
  extractCodexWireApi,
  setCodexWireApi,
} from "./providerConfig/codex/wireApi";
export {
  isCodexGoalModeEnabled,
  setCodexGoalMode,
  isCodexRemoteCompactionEnabled,
  setCodexRemoteCompaction,
} from "./providerConfig/codex/features";
export {
  extractCodexBaseUrl,
  extractCodexExperimentalBearerToken,
  updateCodexExperimentalBearerToken,
  getCodexBaseUrl,
  setCodexBaseUrl,
} from "./providerConfig/codex/baseUrl";
export {
  extractCodexModelName,
  setCodexModelName,
  extractCodexTopLevelInt,
  setCodexTopLevelInt,
  removeCodexTopLevelField,
} from "./providerConfig/codex/model";
