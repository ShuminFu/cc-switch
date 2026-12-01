export type ProviderCategory =
  | "official" // 官方
  | "cn_official" // 开源官方（原"国产官方"）
  | "cloud_provider" // 云服务商（AWS Bedrock 等）
  | "aggregator" // 聚合网站
  | "third_party" // 第三方供应商
  | "custom" // 自定义
  | "omo" // Oh My OpenCode
  | "omo-slim"; // Oh My OpenCode Slim

export interface AppConfig {
  providers: Record<string, Provider>;
  current: string;
}

// 端点候选项（用于端点测速弹窗）
export interface EndpointCandidate {
  id?: string;
  url: string;
  isCustom?: boolean;
}

import type { TemplateType } from "./config/constants";
import type { AppId } from "./lib/api/types";
import type * as G from "./types/generated/ipc";
import type { Refine } from "./types/refine";
export type {
  CustomEndpoint,
  UsageData,
  UsageResult,
  AuthBindingSource,
  AuthBinding,
  ClaudeDesktopModelRoute,
  SkillStorageLocation,
  VisibleApps,
  NotificationSettings,
  SessionManagerSettings,
  SessionManagerConfig,
  SessionSearchHit,
  SessionMessage,
  SessionMessagePage,
  SessionProviderScanStatus,
  McpStatus,
  UniversalProviderApps,
  ClaudeModelConfig,
  CodexModelConfig,
  GeminiModelConfig,
  UniversalProviderModels,
  OpenCodeProviderOptions,
  OpenClawHealthWarning,
  OpenClawToolsConfig,
  HermesModelConfig,
  HermesMemoryLimits,
  WebDavSyncStatus,
  WebDavSyncSettings,
  S3SyncSettings,
  SessionMeta,
  OpenCodeModel,
  OpenCodeProviderConfig,
  OpenClawModelCatalogEntry,
  OpenClawDefaultModel,
  OpenClawAgentsDefaults,
  OpenClawEnvConfig,
} from "./types/generated/ipc";

// Types generated from the Rust serde shapes (CCS-616) with a few fields
// narrowed for the frontend. `Refine` only accepts keys the Rust type has.

/** Usage query script (`meta.usage_script`). */
export type UsageScript = Refine<
  G.UsageScript,
  { language: "javascript"; templateType?: TemplateType }
>;

export type LocalProxyRequestOverrides = Refine<
  G.LocalProxyRequestOverrides,
  { body?: Record<string, unknown> }
>;

/** Per-provider prompt caching (CCS-710); `ttl` is "5m" (default) or "1h". */
export type PromptCachingConfig = Refine<
  G.PromptCachingConfig,
  { ttl?: "5m" | "1h" }
>;

/** Provider metadata (keys as the backend writes them, some snake_case). */
export type ProviderMeta = Refine<
  G.ProviderMeta,
  {
    usage_script?: UsageScript;
    apiFormat?: ClaudeApiFormat;
    apiKeyField?: ClaudeApiKeyField;
    promptCacheRouting?: PromptCacheRoutingMode;
    codexChatReasoning?: CodexChatReasoning;
    localProxyRequestOverrides?: LocalProxyRequestOverrides;
    promptCaching?: PromptCachingConfig;
  }
>;

export type Provider = Refine<
  G.Provider,
  {
    /** Claude: settings.json; Codex: `{ auth, config }`. */
    settingsConfig: Record<string, unknown>;
    category?: ProviderCategory;
    meta?: ProviderMeta;
    /** Defaults to false when absent (`#[serde(default)]`). */
    inFailoverQueue?: boolean;
  }
>;

export type UniversalProvider = Refine<
  G.UniversalProvider,
  { meta?: ProviderMeta }
>;

/**
 * Apps an MCP server is enabled for. The backend stores the apps it manages;
 * other app ids (`claude-desktop`, `openclaw`) are absent and read as
 * `undefined`.
 */
export type McpApps = G.McpApps & Partial<Record<AppId, boolean>>;

export type McpServer = Refine<
  G.McpServer,
  { server: McpServerSpec; apps: McpApps }
>;

/** Response of `get_mcp_config`. */
export type McpConfigResponse = Refine<
  G.McpConfigResponse,
  { servers: Record<string, McpServer> }
>;

export type OpenClawWriteOutcome = G.OpenClawWriteOutcome;

export type SkillSyncMethod = G.SkillSyncMethod;

/**
 * App settings (`get_settings` / `save_settings`), stored in
 * ~/.cc-switch/settings.json and not synced.
 */
export type Settings = Refine<
  G.Settings,
  {
    /** Update channel (CCS-801); missing means stable. */
    updateChannel?: "stable" | "beta";
    /** When to preview the files a provider switch writes (default "never"). */
    switchPreviewMode?: SwitchPreviewMode;
  }
> & {
  /**
   * Sent by the WebDAV auto-sync confirmation, but `AppSettings` has no such
   * field, so the backend drops it on save (CCS-616 finding).
   */
  autoSyncConfirmed?: boolean;
};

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

export type CodexChatThinkingParam =
  | "none"
  | "thinking"
  | "enable_thinking"
  | "reasoning_split";

export type CodexChatEffortParam =
  | "none"
  | "reasoning_effort"
  // OpenRouter 原生归一化对象 reasoning:{effort}（区别于顶层 OpenAI 别名 reasoning_effort）
  | "reasoning.effort";

export type CodexChatEffortValueMode =
  | "passthrough"
  | "low_high"
  | "deepseek"
  // OpenRouter effort 枚举 xhigh|high|medium|low|minimal（无 max，max 钳到 xhigh）
  | "openrouter";

export type CodexChatReasoningOutputFormat =
  | "auto"
  | "reasoning_content"
  | "reasoning"
  | "reasoning_details"
  | "think_tags";

export interface CodexChatReasoning {
  supportsThinking?: boolean;
  supportsEffort?: boolean;
  thinkingParam?: CodexChatThinkingParam;
  effortParam?: CodexChatEffortParam;
  effortValueMode?: CodexChatEffortValueMode;
  // 声明性字段：标注上游 reasoning 回传位置。当前提取靠穷举字段，未读取此值（think_tags 尚未接线）。
  outputFormat?: CodexChatReasoningOutputFormat;
}

export type PromptCacheRoutingMode = "auto" | "enabled" | "disabled";

// Claude API 格式类型
// - "anthropic": 原生 Anthropic Messages API 格式，直接透传
// - "openai_chat": OpenAI Chat Completions 格式，需要格式转换
// - "openai_responses": OpenAI Responses API 格式，需要格式转换
// - "gemini_native": Gemini Native generateContent API 格式，需要格式转换
export type ClaudeApiFormat =
  | "anthropic"
  | "openai_chat"
  | "openai_responses"
  | "gemini_native";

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
export type ClaudeApiKeyField = "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";

export type RemoteSnapshotLayout = "current" | "legacy";

// 远端快照信息（下载前预览）
export interface RemoteSnapshotInfo {
  deviceName: string;
  createdAt: string;
  snapshotId: string;
  version: number;
  protocolVersion: number;
  dbCompatVersion?: number | null;
  compatible: boolean;
  artifacts: string[];
  layout: RemoteSnapshotLayout;
  remotePath: string;
}

// 应用设置类型（用于设置对话框与 Tauri API）
// 存储在本地 ~/.cc-switch/settings.json，不随数据库同步
/** Events that can raise a desktop notification (CCS-727). */
export type NotificationEvent =
  | "failoverSwitch"
  | "breakerOpen"
  | "quotaNearLimit"
  | "syncConflict"
  | "updateAvailable"
  | "switchFailed"
  | "budgetAlert";

// MCP 服务器连接参数（宽松：允许扩展字段）
export interface McpServerSpec {
  // 可选：社区常见 .mcp.json 中 stdio 配置可不写 type
  type?: "stdio" | "http" | "sse";
  // stdio 字段
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  cwd?: string;
  // http 和 sse 字段
  url?: string;
  headers?: Record<string, string>;
  // 通用字段
  [key: string]: unknown;
}

// MCP 服务器映射（id -> McpServer）
export type McpServersMap = Record<string, McpServer>;

// ============================================================================
// 统一供应商（Universal Provider）- 跨应用共享配置
// ============================================================================

// 统一供应商映射（id -> UniversalProvider）
export type UniversalProvidersMap = Record<string, UniversalProvider>;

// ============================================================================
// OpenCode 专属配置（v3.9.2+）
// ============================================================================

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

// OpenClaw 模型配置
export interface OpenClawModel {
  id: string;
  name: string;
  alias?: string;
  reasoning?: boolean; // 是否支持推理模式（如 o1、DeepSeek R1）
  input?: string[]; // 支持的输入类型（如 ["text"]、["text", "image"]）
  cost?: {
    input: number;
    output: number;
    cacheRead?: number; // 缓存读取价格
    cacheWrite?: number; // 缓存写入价格
  };
  contextWindow?: number;
  maxTokens?: number; // 最大输出 token 数
  compat?: {
    maxTokensField?: string; // 最大输出 token 请求字段名（如 "max_tokens"）
  };
}

export type OpenClawToolsProfile = "minimal" | "coding" | "messaging" | "full";

// OpenClaw 供应商配置（settings_config 结构）
// 对应 OpenClaw 的 models.providers.<provider-id> 配置
export interface OpenClawProviderConfig {
  baseUrl?: string; // API 端点
  apiKey?: string; // API 密钥
  api?: string; // API 协议类型（如 "openai-completions"、"anthropic"）
  models?: OpenClawModel[]; // 可用模型列表
  headers?: Record<string, string>; // 自定义请求头（如 User-Agent）
  authHeader?: boolean; // 供应商自定义认证开关（如 Longcat）
}

// ============================================================================
// Hermes Agent 专属配置
// ============================================================================

export type HermesMemoryKind = "memory" | "user";

/** When the switch dialog previews the files a switch writes (CCS-716). */
export type SwitchPreviewMode = "always" | "firstSwitch" | "never";
