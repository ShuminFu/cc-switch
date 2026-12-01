/**
 * Providers: CRUD, switching and its history, profiles, project
 * bindings, quick switch, model lists and stream checks.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type {
  StreamCheckConfig,
  StreamCheckResult,
} from "../connectivity-check";
import type { FetchedModel } from "../model-fetch";
import type { Profile, ProfileScope, ProfilesResponse } from "../profiles";
import type {
  ClaudeDesktopDefaultRoute,
  ClaudeDesktopStatus,
  OperationPreview,
  PreviewOp,
  ProjectBinding,
  ProjectBindingMode,
  ProviderSortUpdate,
  SwitchHistoryEntry,
  SwitchHistoryFileDiff,
  SwitchPreview,
  SwitchResult,
  SwitchRevertResult,
  SwitchRevertTarget,
} from "../providers";
import type { QuickSwitchApp } from "../quickSwitch";
import type { AppId } from "../types";
import type { EndpointLatencyResult } from "../vscode";
import type { TemplateType } from "@/config/constants";
import type {
  CustomEndpoint,
  Provider,
  UniversalProvider,
  UniversalProvidersMap,
  UsageResult,
} from "@/types";

export interface ProvidersCommands {
  add_custom_endpoint: {
    args: { app: AppId; providerId: string; url: string };
    result: void;
  };
  add_provider: {
    args: { provider: Provider; app: AppId; addToLive: boolean | undefined };
    result: boolean;
  };
  apply_profile: {
    args: { id: string; scope: ProfileScope };
    result: string[];
  };
  apply_profile_to_all_apps: {
    args: { profileId: string };
    result: string[];
  };
  bind_project_provider: {
    args: {
      path: string;
      app: AppId;
      providerId: string;
      mode: ProjectBindingMode;
      excludeFromGit?: boolean;
    };
    result: ProjectBinding;
  };
  clear_current_profile: {
    args: { scope: ProfileScope };
    result: void;
  };
  create_profile: {
    args: { name: string; scope: ProfileScope };
    result: Profile;
  };
  delete_profile: {
    args: { id: string };
    result: void;
  };
  delete_provider: {
    args: { id: string; app: AppId };
    result: boolean;
  };
  delete_universal_provider: {
    args: { id: string };
    result: boolean;
  };
  ensure_claude_desktop_official_provider: {
    args: void;
    result: boolean;
  };
  ensure_codex_official_provider: {
    args: void;
    result: boolean;
  };
  fetch_models_for_config: {
    args: {
      baseUrl: string;
      apiKey: string;
      isFullUrl: boolean | undefined;
      modelsUrl: string | undefined;
      customUserAgent: string | undefined;
      apiFormat: "openai" | "anthropic" | "gemini" | undefined;
      providerId?: string;
    };
    result: FetchedModel[];
  };
  get_claude_desktop_default_routes: {
    args: void;
    result: ClaudeDesktopDefaultRoute[];
  };
  get_claude_desktop_status: {
    args: void;
    result: ClaudeDesktopStatus;
  };
  get_current_provider: {
    args: { app: AppId };
    result: string;
  };
  get_custom_endpoints: {
    args: { app: AppId; providerId: string };
    result: CustomEndpoint[];
  };
  get_opencode_live_provider_ids: {
    args: void;
    result: string[];
  };
  get_providers: {
    args: { app: AppId };
    result: Record<string, Provider>;
  };
  get_quick_switch_entries: {
    args: void;
    result: QuickSwitchApp[];
  };
  get_stream_check_config: {
    args: void;
    result: StreamCheckConfig;
  };
  get_switch_history_diff: {
    args: { id: string; reveal?: boolean };
    result: SwitchHistoryFileDiff[];
  };
  get_universal_provider: {
    args: { id: string };
    result: UniversalProvider | null;
  };
  get_universal_providers: {
    args: void;
    result: UniversalProvidersMap;
  };
  hide_mini_switcher: {
    args: void;
    result: void;
  };
  import_claude_desktop_providers_from_claude: {
    args: void;
    result: number;
  };
  import_default_config: {
    args: { app: AppId };
    result: boolean;
  };
  import_opencode_providers_from_live: {
    args: void;
    result: number;
  };
  list_profiles: {
    args: void;
    result: ProfilesResponse;
  };
  list_project_bindings: {
    args: void;
    result: ProjectBinding[];
  };
  list_switch_history: {
    args: { app?: AppId };
    result: SwitchHistoryEntry[];
  };
  preview_operation: {
    args: { op: PreviewOp; reveal?: boolean };
    result: OperationPreview;
  };
  preview_switch: {
    args: { id: string; app: AppId; reveal?: boolean };
    result: SwitchPreview;
  };
  queryProviderUsage: {
    args: { providerId: string; app: AppId };
    result: UsageResult;
  };
  quick_switch_provider: {
    args: { app: AppId; providerId: string };
    result: void;
  };
  read_live_provider_settings: {
    args: { app: AppId };
    /** The app's live config file as JSON; its shape is the app's own. */
    result: unknown;
  };
  remove_custom_endpoint: {
    args: { app: AppId; providerId: string; url: string };
    result: void;
  };
  remove_provider_from_live_config: {
    args: { id: string; app: AppId };
    result: boolean;
  };
  revert_switch_history: {
    args: { id: string; target: SwitchRevertTarget };
    result: SwitchRevertResult;
  };
  revert_switch_history_group: {
    args: { groupId: string; target: SwitchRevertTarget };
    result: SwitchRevertResult;
  };
  save_stream_check_config: {
    args: { config: StreamCheckConfig };
    result: void;
  };
  set_mini_switcher_hotkey: {
    args: { hotkey: string | null };
    result: string | null;
  };
  set_provider_pinned: {
    args: { app: AppId; providerId: string; pinned: boolean };
    result: string[];
  };
  show_mini_switcher: {
    args: void;
    result: void;
  };
  stream_check_all_providers: {
    args: { appType: AppId; proxyTargetsOnly: boolean };
    result: [string, StreamCheckResult][];
  };
  stream_check_provider: {
    args: { appType: AppId; providerId: string };
    result: StreamCheckResult;
  };
  switch_provider: {
    args: { id: string; app: AppId };
    result: SwitchResult;
  };
  sync_universal_provider: {
    args: { id: string };
    result: boolean;
  };
  testUsageScript: {
    args: {
      providerId: string;
      app: AppId;
      scriptCode: string;
      timeout: number | undefined;
      apiKey: string | undefined;
      baseUrl: string | undefined;
      accessToken: string | undefined;
      userId: string | undefined;
      templateType: TemplateType | undefined;
    };
    result: UsageResult;
  };
  test_api_endpoints: {
    args: { urls: string[]; timeoutSecs: number | undefined };
    result: EndpointLatencyResult[];
  };
  unbind_project_provider: {
    args: { path: string; app: AppId };
    result: boolean;
  };
  update_endpoint_last_used: {
    args: { app: AppId; providerId: string; url: string };
    result: void;
  };
  update_profile: {
    args: {
      id: string;
      name: string | undefined;
      resnapshot: boolean | undefined;
      scope: ProfileScope | undefined;
    };
    result: Profile;
  };
  update_provider: {
    args: { provider: Provider; app: AppId; originalId: string | undefined };
    result: boolean;
  };
  update_providers_sort_order: {
    args: { updates: ProviderSortUpdate[]; app: AppId };
    result: boolean;
  };
  upsert_universal_provider: {
    args: { provider: UniversalProvider };
    result: boolean;
  };
}
