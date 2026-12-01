/**
 * App-specific configuration: OpenClaw, Hermes, OMO, workspace files
 * and the Claude plugin.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type {
  DailyMemoryFileInfo,
  DailyMemorySearchResult,
} from "../workspace";
import type {
  HermesMemoryKind,
  HermesMemoryLimits,
  HermesModelConfig,
  OpenClawAgentsDefaults,
  OpenClawDefaultModel,
  OpenClawEnvConfig,
  OpenClawHealthWarning,
  OpenClawModelCatalogEntry,
  OpenClawToolsConfig,
  OpenClawWriteOutcome,
} from "@/types";
import type { ConfigStatus, HermesWriteOutcome } from "@/types/generated/ipc";
import type { OmoLocalFileData } from "@/types/omo";

export interface AppsCommands {
  apply_claude_onboarding_skip: {
    args: void;
    result: boolean;
  };
  apply_claude_plugin_config: {
    args: { official: boolean };
    result: boolean;
  };
  clear_claude_onboarding_skip: {
    args: void;
    result: boolean;
  };
  delete_daily_memory_file: {
    args: { filename: string };
    result: void;
  };
  disable_current_omo: {
    args: void;
    result: void;
  };
  disable_current_omo_slim: {
    args: void;
    result: void;
  };
  get_claude_plugin_status: {
    args: void;
    result: ConfigStatus;
  };
  get_current_omo_provider_id: {
    args: void;
    result: string;
  };
  get_current_omo_slim_provider_id: {
    args: void;
    result: string;
  };
  get_hermes_live_provider: {
    args: { providerId: string };
    result: Record<string, unknown> | null;
  };
  get_hermes_live_provider_ids: {
    args: void;
    result: string[];
  };
  get_hermes_memory: {
    args: { kind: HermesMemoryKind };
    result: string;
  };
  get_hermes_memory_limits: {
    args: void;
    result: HermesMemoryLimits;
  };
  get_hermes_model_config: {
    args: void;
    result: HermesModelConfig | null;
  };
  get_openclaw_agents_defaults: {
    args: void;
    result: OpenClawAgentsDefaults | null;
  };
  get_openclaw_default_model: {
    args: void;
    result: OpenClawDefaultModel | null;
  };
  get_openclaw_env: {
    args: void;
    result: OpenClawEnvConfig;
  };
  get_openclaw_live_provider: {
    args: { providerId: string };
    result: Record<string, unknown> | null;
  };
  get_openclaw_live_provider_ids: {
    args: void;
    result: string[];
  };
  get_openclaw_model_catalog: {
    args: void;
    result: Record<string, OpenClawModelCatalogEntry> | null;
  };
  get_openclaw_tools: {
    args: void;
    result: OpenClawToolsConfig;
  };
  import_hermes_providers_from_live: {
    args: void;
    result: number;
  };
  import_openclaw_providers_from_live: {
    args: void;
    result: number;
  };
  is_claude_plugin_applied: {
    args: void;
    result: boolean;
  };
  launch_hermes_dashboard: {
    args: void;
    result: void;
  };
  list_daily_memory_files: {
    args: void;
    result: DailyMemoryFileInfo[];
  };
  open_hermes_web_ui: {
    args: { path: string | null };
    result: void;
  };
  open_workspace_directory: {
    args: { subdir: "workspace" | "memory" };
    result: boolean;
  };
  read_claude_plugin_config: {
    args: void;
    result: string | null;
  };
  read_daily_memory_file: {
    args: { filename: string };
    result: string | null;
  };
  read_omo_local_file: {
    args: void;
    result: OmoLocalFileData;
  };
  read_omo_slim_local_file: {
    args: void;
    result: OmoLocalFileData;
  };
  read_workspace_file: {
    args: { filename: string };
    result: string | null;
  };
  scan_openclaw_config_health: {
    args: void;
    result: OpenClawHealthWarning[];
  };
  search_daily_memory_files: {
    args: { query: string };
    result: DailyMemorySearchResult[];
  };
  set_hermes_memory: {
    args: { kind: HermesMemoryKind; content: string };
    result: void;
  };
  set_hermes_memory_enabled: {
    args: { kind: HermesMemoryKind; enabled: boolean };
    result: HermesWriteOutcome;
  };
  set_openclaw_agents_defaults: {
    args: { defaults: OpenClawAgentsDefaults };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_default_model: {
    args: { model: OpenClawDefaultModel };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_env: {
    args: { env: OpenClawEnvConfig };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_model_catalog: {
    args: { catalog: Record<string, OpenClawModelCatalogEntry> };
    result: OpenClawWriteOutcome;
  };
  set_openclaw_tools: {
    args: { tools: OpenClawToolsConfig };
    result: OpenClawWriteOutcome;
  };
  write_daily_memory_file: {
    args: { filename: string; content: string };
    result: void;
  };
  write_workspace_file: {
    args: { filename: string; content: string };
    result: void;
  };
}
