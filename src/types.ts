import type { ProviderSettingsJson } from "./types/providerSettings";

/**
 * 供应商分类（由 Rust 生成，REF-02）：official 官方 / cn_official 开源官方 /
 * cloud_provider 云服务商 / aggregator 聚合网站 / third_party 第三方 / custom 自定义 /
 * omo / omo-slim（Oh My OpenCode）
 */
export type ProviderCategory =
  import("./lib/api/bindings/provider").ProviderCategory;

/**
 * 供应商（由 Rust 生成，REF-02）。`settingsConfig` 的形状取决于所属应用，而
 * Provider 不携带应用 id，因此是不透明的 JSON 对象；读取字段请用
 * `settingsOf(config, app)`（REF-24）。
 */
export type Provider = Omit<
  import("./lib/api/bindings/provider").Provider,
  "settingsConfig"
> & { settingsConfig: ProviderSettingsJson };

export interface AppConfig {
  providers: Record<string, Provider>;
  current: string;
}

// 自定义端点配置
/** 由 Rust 生成（REF-02） */
export type CustomEndpoint =
  import("./lib/api/bindings/provider").CustomEndpoint;

// 端点候选项（用于端点测速弹窗）
export interface EndpointCandidate {
  id?: string;
  url: string;
  isCustom?: boolean;
}

// 用量查询脚本配置（由 Rust 生成，REF-02）
export type UsageScript = import("./lib/api/bindings/provider").UsageScript;

const DEFAULT_USAGE_SCRIPT: UsageScript = {
  enabled: false,
  language: "javascript",
  code: "",
  timeout: 10,
  autoQueryInterval: 5,
};

export function createUsageScript(
  overrides?: Partial<UsageScript>,
): UsageScript {
  return { ...DEFAULT_USAGE_SCRIPT, ...overrides };
}

// 单个套餐用量数据
// 用量查询结果（支持多套餐）；由 Rust 生成（REF-02）
export type UsageData = import("./lib/api/bindings/provider").UsageData;
export type UsageResult = import("./lib/api/bindings/provider").UsageResult;

/** 由 Rust 生成（REF-02） */
export type AuthBindingSource =
  import("./lib/api/bindings/provider").AuthBindingSource;
export type AuthBinding = import("./lib/api/bindings/provider").AuthBinding;

/** 由 Rust 生成（REF-02） */
export type ClaudeDesktopModelRoute =
  import("./lib/api/bindings/provider").ClaudeDesktopModelRoute;

/** Codex Responses -> Chat 的 reasoning 能力描述（由 Rust 生成，REF-02） */
export type CodexChatThinkingParam =
  import("./lib/api/bindings/provider").CodexChatThinkingParam;
export type CodexChatEffortParam =
  import("./lib/api/bindings/provider").CodexChatEffortParam;
export type CodexChatEffortValueMode =
  import("./lib/api/bindings/provider").CodexChatEffortValueMode;
export type CodexChatReasoningOutputFormat =
  import("./lib/api/bindings/provider").CodexChatReasoningOutputFormat;
export type CodexChatReasoning =
  import("./lib/api/bindings/provider").CodexChatReasoningConfig;

export type PromptCacheRoutingMode =
  import("./lib/api/bindings/provider").PromptCacheRoutingMode;

/** 由 Rust 生成（REF-02） */
export type LocalProxyRequestOverrides =
  import("./lib/api/bindings/provider").LocalProxyRequestOverrides;

/** 供应商元数据（由 Rust 生成，REF-02；字段名与后端一致） */
export type ProviderMeta = import("./lib/api/bindings/provider").ProviderMeta;

// Skill 同步方式 / 存储位置（由 Rust 生成，REF-02）
export type SkillSyncMethod = import("./lib/api/bindings/settings").SyncMethod;
export type SkillStorageLocation =
  import("./lib/api/bindings/settings").SkillStorageLocation;

// Claude API 格式类型
// - "anthropic": 原生 Anthropic Messages API 格式，直接透传
// - "openai_chat": OpenAI Chat Completions 格式，需要格式转换
// - "openai_responses": OpenAI Responses API 格式，需要格式转换
// - "gemini_native": Gemini Native generateContent API 格式，需要格式转换
export type ClaudeApiFormat =
  import("./lib/api/bindings/provider").ProviderApiFormat;

// Codex API 格式类型
// - "openai_responses": OpenAI Responses API 格式，直接透传
// - "openai_chat": OpenAI Chat Completions 格式，需要本地路由转换
// - "anthropic": native Anthropic Messages format, needs local routing to convert to Responses
export type CodexApiFormat = "openai_responses" | "openai_chat" | "anthropic";

export interface CodexCatalogModel {
  model: string;
  displayName?: string;
  contextWindow?: string | number;
  // Hidden provider capability metadata for the generated model catalog.
  // supportsParallelToolCalls is native-profile-only; inputModalities wins over
  // automatic text-only model detection for every profile.
  supportsParallelToolCalls?: boolean;
  inputModalities?: string[];
  // Vendor's OFFICIAL base_instructions (model identity / system preamble).
  // Codex requires this field in every catalog entry; when omitted the backend
  // falls back to a neutral default. e.g. MiMo "developed by Xiaomi".
  baseInstructions?: string;
}

// Claude 认证字段类型
export type ClaudeApiKeyField =
  import("./lib/api/bindings/provider").ClaudeApiKeyField;

// 主页面显示的应用配置（由 Rust 生成，REF-02）
export type VisibleApps = import("./lib/api/bindings/settings").VisibleApps;

// WebDAV / S3 同步配置与状态（由 Rust 生成，REF-02）
export type WebDavSyncStatus =
  import("./lib/api/bindings/settings").WebDavSyncStatus;
export type WebDavSyncSettings =
  import("./lib/api/bindings/settings").WebDavSyncSettings;

export type S3SyncSettings =
  import("./lib/api/bindings/settings").S3SyncSettings;

/** 由 Rust 生成（REF-02） */
export type RemoteSnapshotLayout =
  import("./lib/api/bindings/webdav_sync").RemoteSnapshotLayout;

// 远端快照信息（下载前预览）
/** 由 Rust 生成（REF-02） */
export type RemoteSnapshotInfo =
  import("./lib/api/bindings/webdav_sync").RemoteSnapshotInfo;

// 应用设置类型（用于设置对话框与 Tauri API）
// 存储在本地 ~/.cc-switch/settings.json，不随数据库同步
/**
 * 应用设置（由 Rust 生成，REF-02）：存于本机 `~/.cc-switch/settings.json`，
 * 不随数据库同步。始终发送的开关为必填，其余字段可缺省。
 */
export type Settings = import("./lib/api/bindings/settings").AppSettings;

// 会话管理类型由 Rust 生成（REF-02，`src/lib/api/bindings/sessions.ts`）
export type {
  SessionMeta,
  SessionMessage,
  SessionMessagesPage,
} from "@/lib/api/bindings/sessions";

// MCP 服务器连接参数（宽松：允许扩展字段）
/** MCP 服务器定义（由 Rust 的 McpServerSpecShape 生成，REF-24）；
 * 社区配置里的额外字段原样保留 */
export type McpServerSpec = import("./lib/api/bindings/mcp").McpServerSpec & {
  [key: string]: unknown;
};

/** v3.7.0: MCP 服务器应用启用状态，由 Rust 生成（REF-24）。
 * 只包含支持 MCP 的应用：没有 `claude-desktop` / `openclaw`。 */
export type McpApps = import("./lib/api/bindings/mcp").McpApps;

/** MCP 服务器条目（v3.7.0 统一结构），由 Rust 生成（REF-02）。
 * 旧版的 `enabled` / `source` 字段后端从不返回，已不在类型中。 */
export type McpServer = import("./lib/api/bindings/mcp").McpServer;

// MCP 服务器映射（id -> McpServer）
export type McpServersMap = Record<string, McpServer>;

// MCP 配置状态
export interface McpStatus {
  userConfigPath: string;
  userConfigExists: boolean;
  serverCount: number;
}

/** 来自 config.json 的 MCP 列表响应：值是启用于该应用的服务器规格（`McpServer.server`），
 * 由 Rust 生成（REF-02） */
export type McpConfigResponse =
  import("./lib/api/bindings/mcp").McpConfigResponse;

// ============================================================================
// 统一供应商（Universal Provider）- 跨应用共享配置
// ============================================================================

// 统一供应商（跨应用共享配置）及其应用开关、各应用模型配置；由 Rust 生成（REF-02）
export type UniversalProviderApps =
  import("./lib/api/bindings/provider").UniversalProviderApps;
export type ClaudeModelConfig =
  import("./lib/api/bindings/provider").ClaudeModelConfig;
export type CodexModelConfig =
  import("./lib/api/bindings/provider").CodexModelConfig;
export type GeminiModelConfig =
  import("./lib/api/bindings/provider").GeminiModelConfig;
export type UniversalProviderModels =
  import("./lib/api/bindings/provider").UniversalProviderModels;
export type UniversalProvider =
  import("./lib/api/bindings/provider").UniversalProvider;

// 统一供应商映射（id -> UniversalProvider）
export type UniversalProvidersMap = Record<string, UniversalProvider>;

// ============================================================================
// OpenCode 专属配置（v3.9.2+）
// ============================================================================

/** OpenCode 供应商配置（settings_config 结构），由 Rust 生成（REF-24）；
 * 未列出的字段（cost、modalities、timeout 等）原样保留 */
export type OpenCodeProviderConfig =
  import("./lib/api/bindings/provider_settings").OpenCodeProviderConfig;
export type OpenCodeProviderOptions =
  import("./lib/api/bindings/provider_settings").OpenCodeProviderOptions;
export type OpenCodeModel =
  import("./lib/api/bindings/provider_settings").OpenCodeModel;

// OpenCode MCP 服务器配置（与统一格式不同）
export interface OpenCodeMcpServerSpec {
  type: "local" | "remote";
  // local 类型字段
  command?: string[]; // 与统一格式不同：命令和参数合并为数组
  environment?: Record<string, string>; // 与统一格式不同：使用 environment 而非 env
  // remote 类型字段
  url?: string;
  headers?: Record<string, string>;
  // 通用字段
  enabled?: boolean;
}

// ============================================================================
// OpenClaw 专属配置（v3.11.0+）
// ============================================================================

/** OpenClaw 模型条目，由 Rust 生成（REF-24） */
export type OpenClawModel =
  import("./lib/api/bindings/provider_settings").OpenClawModel;

/** OpenClaw 默认模型配置（agents.defaults.model），由 Rust 生成（REF-02） */
export type OpenClawDefaultModel =
  import("./lib/api/bindings/openclaw").OpenClawDefaultModel;

/** OpenClaw 模型目录条目（agents.defaults.models 中的值），由 Rust 生成（REF-02） */
export type OpenClawModelCatalogEntry =
  import("./lib/api/bindings/openclaw").OpenClawModelCatalogEntry;

/** 由 Rust 生成（REF-02） */
export type OpenClawHealthWarning =
  import("./lib/api/bindings/openclaw").OpenClawHealthWarning;
export type OpenClawWriteOutcome =
  import("./lib/api/bindings/openclaw").OpenClawWriteOutcome;

export type OpenClawToolsProfile = "minimal" | "coding" | "messaging" | "full";

/** OpenClaw 供应商配置（models.providers.<provider-id>），由 Rust 生成（REF-24） */
export type OpenClawProviderConfig =
  import("./lib/api/bindings/provider_settings").OpenClawProviderConfig;

/** OpenClaw agents.defaults 完整配置（未知字段原样保留），由 Rust 生成（REF-02） */
export type OpenClawAgentsDefaults =
  import("./lib/api/bindings/openclaw").OpenClawAgentsDefaults;

/** OpenClaw env 配置（openclaw.json 的 env 节点），由 Rust 生成（REF-02） */
export type OpenClawEnvConfig =
  import("./lib/api/bindings/openclaw").OpenClawEnvConfig;

/** OpenClaw tools 配置（openclaw.json 的 tools 节点），由 Rust 生成（REF-02） */
export type OpenClawToolsConfig =
  import("./lib/api/bindings/openclaw").OpenClawToolsConfig;

// ============================================================================
// Hermes Agent 专属配置
// ============================================================================

/** 由 Rust 生成（REF-02） */
export type HermesModelConfig =
  import("./lib/api/bindings/hermes").HermesModelConfig;

export type HermesMemoryKind = "memory" | "user";

export interface HermesMemoryLimits {
  memory: number;
  user: number;
  memoryEnabled: boolean;
  userEnabled: boolean;
}
