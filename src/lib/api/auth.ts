import { commands as authCommands } from "./bindings/auth";
import { unwrap, unwrapAs } from "@/lib/api/invoke";

export type ManagedAuthProvider = "github_copilot" | "codex_oauth";

export interface ManagedAuthAccount {
  id: string;
  provider: ManagedAuthProvider;
  login: string;
  avatar_url: string | null;
  authenticated_at: number;
  is_default: boolean;
  github_domain: string;
}

export interface ManagedAuthStatus {
  provider: ManagedAuthProvider;
  authenticated: boolean;
  default_account_id: string | null;
  migration_error?: string | null;
  accounts: ManagedAuthAccount[];
}

export interface ManagedAuthDeviceCodeResponse {
  provider: ManagedAuthProvider;
  device_code: string;
  user_code: string;
  verification_uri: string;
  expires_in: number;
  interval: number;
}

export async function authStartLogin(
  authProvider: ManagedAuthProvider,
  githubDomain?: string,
): Promise<ManagedAuthDeviceCodeResponse> {
  return unwrapAs(
    authCommands.authStartLogin(authProvider, (githubDomain || null) ?? null),
  );
}

export async function authPollForAccount(
  authProvider: ManagedAuthProvider,
  deviceCode: string,
  githubDomain?: string,
): Promise<ManagedAuthAccount | null> {
  return unwrapAs(
    authCommands.authPollForAccount(
      authProvider,
      deviceCode,
      (githubDomain || null) ?? null,
    ),
  );
}

export async function authListAccounts(
  authProvider: ManagedAuthProvider,
): Promise<ManagedAuthAccount[]> {
  return unwrapAs(authCommands.authListAccounts(authProvider));
}

export async function authGetStatus(
  authProvider: ManagedAuthProvider,
): Promise<ManagedAuthStatus> {
  return unwrapAs(authCommands.authGetStatus(authProvider));
}

export async function authRemoveAccount(
  authProvider: ManagedAuthProvider,
  accountId: string,
): Promise<void> {
  return unwrap(authCommands.authRemoveAccount(authProvider, accountId));
}

export async function authSetDefaultAccount(
  authProvider: ManagedAuthProvider,
  accountId: string,
): Promise<void> {
  return unwrap(authCommands.authSetDefaultAccount(authProvider, accountId));
}

export async function authLogout(
  authProvider: ManagedAuthProvider,
): Promise<void> {
  return unwrap(authCommands.authLogout(authProvider));
}

export const authApi = {
  authStartLogin,
  authPollForAccount,
  authListAccounts,
  authGetStatus,
  authRemoveAccount,
  authSetDefaultAccount,
  authLogout,
};
