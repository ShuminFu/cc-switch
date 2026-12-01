/**
 * Managed OAuth accounts (GitHub Copilot, Codex).
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type {
  ManagedAuthAccount,
  ManagedAuthDeviceCodeResponse,
  ManagedAuthProvider,
  ManagedAuthStatus,
} from "../auth";
import type {
  CopilotAuthStatus,
  CopilotDeviceCodeResponse,
  CopilotModel,
  CopilotUsageResponse,
  GitHubAccount,
} from "../copilot";
import type { FetchedModel } from "../model-fetch";
import type { SubscriptionQuota } from "@/types/subscription";

export interface AuthCommands {
  auth_get_status: {
    args: { authProvider: ManagedAuthProvider };
    result: ManagedAuthStatus;
  };
  auth_list_accounts: {
    args: { authProvider: ManagedAuthProvider };
    result: ManagedAuthAccount[];
  };
  auth_logout: {
    args: { authProvider: ManagedAuthProvider };
    result: void;
  };
  auth_poll_for_account: {
    args: {
      authProvider: ManagedAuthProvider;
      deviceCode: string;
      githubDomain: string | null;
    };
    result: ManagedAuthAccount | null;
  };
  auth_remove_account: {
    args: { authProvider: ManagedAuthProvider; accountId: string };
    result: void;
  };
  auth_set_default_account: {
    args: { authProvider: ManagedAuthProvider; accountId: string };
    result: void;
  };
  auth_start_login: {
    args: { authProvider: ManagedAuthProvider; githubDomain: string | null };
    result: ManagedAuthDeviceCodeResponse;
  };
  copilot_get_auth_status: {
    args: void;
    result: CopilotAuthStatus;
  };
  copilot_get_models: {
    args: void;
    result: CopilotModel[];
  };
  copilot_get_models_for_account: {
    args: { accountId: string };
    result: CopilotModel[];
  };
  copilot_get_usage: {
    args: void;
    result: CopilotUsageResponse;
  };
  copilot_get_usage_for_account: {
    args: { accountId: string };
    result: CopilotUsageResponse;
  };
  copilot_is_authenticated: {
    args: void;
    result: boolean;
  };
  copilot_list_accounts: {
    args: void;
    result: GitHubAccount[];
  };
  copilot_logout: {
    args: void;
    result: void;
  };
  copilot_poll_for_account: {
    args: { deviceCode: string; githubDomain?: string | null };
    result: GitHubAccount | null;
  };
  copilot_poll_for_auth: {
    args: { deviceCode: string; githubDomain?: string | null };
    result: boolean;
  };
  copilot_remove_account: {
    args: { accountId: string };
    result: void;
  };
  copilot_set_default_account: {
    args: { accountId: string };
    result: void;
  };
  copilot_start_device_flow: {
    args: { githubDomain?: string | null };
    result: CopilotDeviceCodeResponse;
  };
  get_codex_oauth_models: {
    args: { accountId: string | null };
    result: FetchedModel[];
  };
  get_codex_oauth_quota: {
    args: { accountId: string | null };
    result: SubscriptionQuota;
  };
}
