import { commands } from "@/types/generated/commands";
import type { ManagedAuthAccount } from "@/types/generated/ManagedAuthAccount";
import type { ManagedAuthStatus } from "@/types/generated/ManagedAuthStatus";
import type { ManagedAuthDeviceCodeResponse } from "@/types/generated/ManagedAuthDeviceCodeResponse";
export type {
  ManagedAuthAccount,
  ManagedAuthStatus,
  ManagedAuthDeviceCodeResponse,
};

export type ManagedAuthProvider = "github_copilot" | "codex_oauth";

export async function authStartLogin(
  authProvider: ManagedAuthProvider,
  githubDomain?: string,
): Promise<ManagedAuthDeviceCodeResponse> {
  return commands.authStartLogin({
    authProvider,
    githubDomain: githubDomain || null,
  });
}

export async function authPollForAccount(
  authProvider: ManagedAuthProvider,
  deviceCode: string,
  githubDomain?: string,
): Promise<ManagedAuthAccount | null> {
  return commands.authPollForAccount({
    authProvider,
    deviceCode,
    githubDomain: githubDomain || null,
  });
}

export async function authListAccounts(
  authProvider: ManagedAuthProvider,
): Promise<ManagedAuthAccount[]> {
  return commands.authListAccounts({
    authProvider,
  });
}

export async function authGetStatus(
  authProvider: ManagedAuthProvider,
): Promise<ManagedAuthStatus> {
  return commands.authGetStatus({
    authProvider,
  });
}

export async function authRemoveAccount(
  authProvider: ManagedAuthProvider,
  accountId: string,
): Promise<void> {
  return commands.authRemoveAccount({
    authProvider,
    accountId,
  });
}

export async function authSetDefaultAccount(
  authProvider: ManagedAuthProvider,
  accountId: string,
): Promise<void> {
  return commands.authSetDefaultAccount({
    authProvider,
    accountId,
  });
}

export async function authLogout(
  authProvider: ManagedAuthProvider,
): Promise<void> {
  return commands.authLogout({
    authProvider,
  });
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
