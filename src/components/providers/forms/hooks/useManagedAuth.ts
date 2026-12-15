import { useState, useCallback, useRef, useEffect } from "react";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { authApi, settingsApi } from "@/lib/api";
import { copyText } from "@/lib/clipboard";
import type {
  ManagedAuthProvider,
  ManagedAuthStatus,
  ManagedAuthDeviceCodeResponse,
} from "@/lib/api";
import { managedAuthKeys } from "@/lib/query/keys";

type PollingState = "idle" | "polling" | "success" | "error";

export function useManagedAuth(
  authProvider: ManagedAuthProvider,
  githubDomain?: string,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const queryKey = managedAuthKeys.status(authProvider);

  const [pollingState, setPollingState] = useState<PollingState>("idle");
  const [deviceCode, setDeviceCode] =
    useState<ManagedAuthDeviceCodeResponse | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Identifies the current login attempt. startAuth, cancelAuth, expiry and
  // unmount bump it, so callbacks from an older attempt bail out (CCS-243).
  const flowIdRef = useRef(0);
  const pollTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const expiryTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const {
    data: authStatus,
    isLoading: isLoadingStatus,
    refetch: refetchStatus,
  } = useQuery<ManagedAuthStatus>({
    queryKey,
    queryFn: () => authApi.authGetStatus(authProvider),
    staleTime: 30000,
  });

  const stopPolling = useCallback(() => {
    if (pollTimerRef.current) {
      clearTimeout(pollTimerRef.current);
      pollTimerRef.current = null;
    }
    if (expiryTimerRef.current) {
      clearTimeout(expiryTimerRef.current);
      expiryTimerRef.current = null;
    }
  }, []);

  useEffect(() => {
    return () => {
      // A start or poll still in flight must not open the browser or
      // schedule timers after unmount.
      flowIdRef.current += 1;
      stopPolling();
    };
  }, [stopPolling]);

  // The mutation variable is the flow id of the attempt that started it.
  const startLoginMutation = useMutation<
    ManagedAuthDeviceCodeResponse,
    Error,
    number
  >({
    mutationFn: () => authApi.authStartLogin(authProvider, githubDomain),
    onSuccess: async (response, flowId) => {
      const isStale = () => flowId !== flowIdRef.current;
      if (isStale()) return;

      setDeviceCode(response);
      setPollingState("polling");
      setError(null);

      try {
        await copyText(response.user_code);
      } catch (e) {
        console.debug("[ManagedAuth] Failed to copy user code:", e);
      }
      if (isStale()) return;

      try {
        await settingsApi.openExternal(response.verification_uri);
      } catch (e) {
        console.debug("[ManagedAuth] Failed to open browser:", e);
      }
      if (isStale()) return;

      // Add a small buffer on top of GitHub's suggested interval to avoid
      // hitting slow_down responses too aggressively during device polling.
      let interval = Math.max((response.interval || 5) + 3, 8) * 1000;
      const expiresAt = Date.now() + response.expires_in * 1000;

      const expire = () => {
        if (isStale()) return;
        // End this flow so a poll still in flight does not reschedule.
        flowIdRef.current += 1;
        stopPolling();
        setPollingState("error");
        setError(
          t("providerForm.deviceCodeExpired", {
            defaultValue: "Device code expired. Please try again.",
          }),
        );
      };

      // Each poll schedules the next one only after it finishes, so polls
      // never overlap and at most one poll timer exists.
      const pollOnce = async () => {
        pollTimerRef.current = null;
        if (isStale()) return;
        if (Date.now() > expiresAt) {
          expire();
          return;
        }

        try {
          const newAccount = await authApi.authPollForAccount(
            authProvider,
            response.device_code,
            githubDomain,
          );
          if (isStale()) return;
          if (newAccount) {
            stopPolling();
            setPollingState("success");
            await refetchStatus();
            await queryClient.invalidateQueries({ queryKey });
            if (isStale()) return;
            setPollingState("idle");
            setDeviceCode(null);
            return;
          }
        } catch (e) {
          if (isStale()) return;
          const errorMessage = e instanceof Error ? e.message : String(e);
          if (errorMessage.includes("slow_down")) {
            // Defensive: auth_poll_for_account currently turns Copilot's
            // slow_down into a pending result (the backend enforces the longer
            // gap itself), and Codex OAuth never reports it. Should a provider
            // surface it as an error, follow RFC 8628: add 5 seconds to this
            // and every later poll.
            interval += 5000;
          } else if (!errorMessage.includes("pending")) {
            stopPolling();
            setPollingState("error");
            setError(errorMessage);
            return;
          }
        }

        pollTimerRef.current = setTimeout(() => void pollOnce(), interval);
      };

      stopPolling();
      expiryTimerRef.current = setTimeout(expire, response.expires_in * 1000);
      void pollOnce();
    },
    onError: (e, flowId) => {
      if (flowId !== flowIdRef.current) return;
      setPollingState("error");
      setError(e instanceof Error ? e.message : String(e));
    },
  });

  const logoutMutation = useMutation({
    mutationFn: () => authApi.authLogout(authProvider),
    onSuccess: async () => {
      setPollingState("idle");
      setDeviceCode(null);
      setError(null);
      queryClient.setQueryData(queryKey, {
        provider: authProvider,
        authenticated: false,
        default_account_id: null,
        accounts: [],
      });
      await queryClient.invalidateQueries({ queryKey });
    },
    onError: async (e) => {
      console.error("[ManagedAuth] Failed to logout:", e);
      setError(e instanceof Error ? e.message : String(e));
      await refetchStatus();
    },
  });

  const removeAccountMutation = useMutation({
    mutationFn: (accountId: string) =>
      authApi.authRemoveAccount(authProvider, accountId),
    onSuccess: async () => {
      setPollingState("idle");
      setDeviceCode(null);
      setError(null);
      await refetchStatus();
      await queryClient.invalidateQueries({ queryKey });
    },
    onError: (e) => {
      console.error("[ManagedAuth] Failed to remove account:", e);
      setError(e instanceof Error ? e.message : String(e));
    },
  });

  const setDefaultAccountMutation = useMutation({
    mutationFn: (accountId: string) =>
      authApi.authSetDefaultAccount(authProvider, accountId),
    onSuccess: async () => {
      await refetchStatus();
      await queryClient.invalidateQueries({ queryKey });
    },
    onError: (e) => {
      console.error("[ManagedAuth] Failed to set default account:", e);
      setError(e instanceof Error ? e.message : String(e));
    },
  });

  const startAuth = useCallback(() => {
    flowIdRef.current += 1;
    setPollingState("idle");
    setDeviceCode(null);
    setError(null);
    stopPolling();
    startLoginMutation.mutate(flowIdRef.current);
  }, [startLoginMutation, stopPolling]);

  const cancelAuth = useCallback(() => {
    flowIdRef.current += 1;
    stopPolling();
    setPollingState("idle");
    setDeviceCode(null);
    setError(null);
  }, [stopPolling]);

  const logout = useCallback(() => {
    logoutMutation.mutate();
  }, [logoutMutation]);

  const removeAccount = useCallback(
    (accountId: string) => {
      removeAccountMutation.mutate(accountId);
    },
    [removeAccountMutation],
  );

  const setDefaultAccount = useCallback(
    (accountId: string) => {
      setDefaultAccountMutation.mutate(accountId);
    },
    [setDefaultAccountMutation],
  );

  const accounts = authStatus?.accounts ?? [];

  return {
    authStatus,
    isLoadingStatus,
    accounts,
    hasAnyAccount: accounts.length > 0,
    isAuthenticated: authStatus?.authenticated ?? false,
    defaultAccountId: authStatus?.default_account_id ?? null,
    migrationError: authStatus?.migration_error ?? null,
    pollingState,
    deviceCode,
    error,
    isPolling: pollingState === "polling",
    isAddingAccount: startLoginMutation.isPending || pollingState === "polling",
    isRemovingAccount: removeAccountMutation.isPending,
    isSettingDefaultAccount: setDefaultAccountMutation.isPending,
    startAuth,
    addAccount: startAuth,
    cancelAuth,
    logout,
    removeAccount,
    setDefaultAccount,
    refetchStatus,
  };
}
