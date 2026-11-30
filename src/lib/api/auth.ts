import { commands as authCommands } from "./bindings/auth";
import { unwrap } from "@/lib/api/invoke";

export type ManagedAuthProvider = "github_copilot" | "codex_oauth";

/** 由 Rust 生成（REF-02） */
export type ManagedAuthAccount = import("./bindings/auth").ManagedAuthAccount;

/** 由 Rust 生成（REF-02） */
export type ManagedAuthStatus = import("./bindings/auth").ManagedAuthStatus;

/** 由 Rust 生成（REF-02） */
export type ManagedAuthDeviceCodeResponse =
  import("./bindings/auth").ManagedAuthDeviceCodeResponse;

export async function authStartLogin(
  authProvider: ManagedAuthProvider,
  githubDomain?: string,
): Promise<ManagedAuthDeviceCodeResponse> {
  return unwrap(
    authCommands.authStartLogin(authProvider, (githubDomain || null) ?? null),
  );
}

export async function authPollForAccount(
  authProvider: ManagedAuthProvider,
  deviceCode: string,
  githubDomain?: string,
): Promise<ManagedAuthAccount | null> {
  return unwrap(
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
  return unwrap(authCommands.authListAccounts(authProvider));
}

export async function authGetStatus(
  authProvider: ManagedAuthProvider,
): Promise<ManagedAuthStatus> {
  return unwrap(authCommands.authGetStatus(authProvider));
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
