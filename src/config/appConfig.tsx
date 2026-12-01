import React from "react";
import type { AppId } from "@/lib/api/types";
import {
  ClaudeIcon,
  CodexIcon,
  GeminiIcon,
  OpenClawIcon,
} from "@/components/BrandIcons";
import { ProviderIcon } from "@/components/ProviderIcon";
import appCapabilitiesTable from "./appCapabilities.generated.json";

export interface AppConfig {
  label: string;
  icon: React.ReactNode;
  activeClass: string;
  badgeClass: string;
}

export const APP_IDS: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

/** 由 Rust 导出的应用功能表（REF-10），后端 `AppType::capabilities()` 为唯一来源 */
export type AppCapabilities = import("@/lib/api/bindings/misc").AppCapabilities;

export const APP_CAPABILITIES = Object.fromEntries(
  appCapabilitiesTable.map((entry) => [entry.app, entry.capabilities]),
) as Record<AppId, AppCapabilities>;

const appsWith = (feature: keyof AppCapabilities): AppId[] =>
  APP_IDS.filter((id) => APP_CAPABILITIES[id][feature]);

/** App IDs shown in Skills panels (excludes OpenClaw — it doesn't support Skills) */
export const SKILLS_APP_IDS: AppId[] = appsWith("skills");

/**
 * 支持本地代理接管 + 故障转移的应用（UX-19）。字面量保留以得到联合类型，
 * `tests/config/appCapabilities.test.ts` 保证它与功能表一致。头部开关、代理面板的队列分组
 * 以及 App.tsx 的显示条件都以此为准，新增应用只需改这里。
 */
export const PROXY_TAKEOVER_APPS = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
] as const satisfies readonly AppId[];

export type ProxyTakeoverAppId = (typeof PROXY_TAKEOVER_APPS)[number];

export const isProxyTakeoverApp = (id: AppId): id is ProxyTakeoverAppId =>
  (PROXY_TAKEOVER_APPS as readonly AppId[]).includes(id);

/**
 * 多供应商共存的应用（FEAT-09）：接管时每个供应商条目单独经本地代理转发，
 * 请求指明了供应商与模型，因此没有故障转移队列。
 */
export const PER_PROVIDER_ROUTING_APPS = [
  "opencode",
  "openclaw",
  "hermes",
] as const satisfies readonly ProxyTakeoverAppId[];

export const isPerProviderRoutingApp = (id: AppId): boolean =>
  (PER_PROVIDER_ROUTING_APPS as readonly AppId[]).includes(id);

/** 有 MCP 启用标记的应用，即 Rust `McpApps` 的字段（REF-24） */
export type McpAppId = keyof import("@/lib/api/bindings/mcp").McpApps;

// `Record<McpAppId, true>` fails to compile if this list drifts from the
// generated `McpApps` (a missing or an extra app).
const MCP_APP_FLAGS: Record<McpAppId, true> = {
  claude: true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  hermes: true,
};

export const isMcpApp = (id: AppId): id is McpAppId => id in MCP_APP_FLAGS;

/** App IDs shown in MCP panels (excludes OpenClaw); `tests/config/appCapabilities.test.ts`
 * checks that the filter drops no app the capability table marks `mcp` */
export const MCP_APP_IDS: McpAppId[] = appsWith("mcp").filter(isMcpApp);

/** 支持提示词文件的应用 */
export const PROMPTS_APP_IDS: AppId[] = appsWith("prompts");

/** 支持配置档（Profile）的应用 */
export const PROFILES_APP_IDS: AppId[] = appsWith("profiles");

export const APP_ICON_MAP: Record<AppId, AppConfig> = {
  claude: {
    label: "Claude",
    icon: <ClaudeIcon size={14} />,
    activeClass:
      "bg-orange-500/10 ring-1 ring-orange-500/20 hover:bg-orange-500/20 text-orange-600 dark:text-orange-400",
    badgeClass:
      "bg-orange-500/10 text-orange-700 dark:text-orange-300 hover:bg-orange-500/20 border-0 gap-1.5",
  },
  "claude-desktop": {
    label: "Claude Desktop",
    icon: <ClaudeIcon size={14} />,
    activeClass:
      "bg-amber-500/10 ring-1 ring-amber-500/20 hover:bg-amber-500/20 text-amber-700 dark:text-amber-300",
    badgeClass:
      "bg-amber-500/10 text-amber-700 dark:text-amber-300 hover:bg-amber-500/20 border-0 gap-1.5",
  },
  codex: {
    label: "Codex",
    icon: <CodexIcon size={14} />,
    activeClass:
      "bg-green-500/10 ring-1 ring-green-500/20 hover:bg-green-500/20 text-green-600 dark:text-green-400",
    badgeClass:
      "bg-green-500/10 text-green-700 dark:text-green-300 hover:bg-green-500/20 border-0 gap-1.5",
  },
  gemini: {
    label: "Gemini",
    icon: <GeminiIcon size={14} />,
    activeClass:
      "bg-blue-500/10 ring-1 ring-blue-500/20 hover:bg-blue-500/20 text-blue-600 dark:text-blue-400",
    badgeClass:
      "bg-blue-500/10 text-blue-700 dark:text-blue-300 hover:bg-blue-500/20 border-0 gap-1.5",
  },
  grokbuild: {
    label: "Grok Build",
    icon: (
      <ProviderIcon
        icon="grok"
        name="Grok Build"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-cyan-500/10 ring-1 ring-cyan-500/20 hover:bg-cyan-500/20 text-cyan-700 dark:text-cyan-300",
    badgeClass:
      "bg-cyan-500/10 text-cyan-700 dark:text-cyan-300 hover:bg-cyan-500/20 border-0 gap-1.5",
  },
  opencode: {
    label: "OpenCode",
    icon: (
      <ProviderIcon
        icon="opencode"
        name="OpenCode"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-indigo-500/10 ring-1 ring-indigo-500/20 hover:bg-indigo-500/20 text-indigo-600 dark:text-indigo-400",
    badgeClass:
      "bg-indigo-500/10 text-indigo-700 dark:text-indigo-300 hover:bg-indigo-500/20 border-0 gap-1.5",
  },
  openclaw: {
    label: "OpenClaw",
    icon: <OpenClawIcon size={14} />,
    activeClass:
      "bg-rose-500/10 ring-1 ring-rose-500/20 hover:bg-rose-500/20 text-rose-600 dark:text-rose-400",
    badgeClass:
      "bg-rose-500/10 text-rose-700 dark:text-rose-300 hover:bg-rose-500/20 border-0 gap-1.5",
  },
  hermes: {
    label: "Hermes",
    icon: (
      <ProviderIcon
        icon="hermes"
        name="Hermes"
        size={14}
        showFallback={false}
      />
    ),
    activeClass:
      "bg-violet-500/10 ring-1 ring-violet-500/20 hover:bg-violet-500/20 text-violet-600 dark:text-violet-400",
    badgeClass:
      "bg-violet-500/10 text-violet-700 dark:text-violet-300 hover:bg-violet-500/20 border-0 gap-1.5",
  },
};

/** 应用的显示名称（来自 APP_ICON_MAP，避免各处硬编码，UX-19）。 */
export const getAppLabel = (id: AppId): string => APP_ICON_MAP[id]?.label ?? id;
