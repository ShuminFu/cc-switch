import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";

const authApi = vi.hoisted(() => ({
  authGetStatus: vi.fn(),
  authStartLogin: vi.fn(),
  authPollForAccount: vi.fn(),
  authLogout: vi.fn(),
  authRemoveAccount: vi.fn(),
  authSetDefaultAccount: vi.fn(),
}));
const settingsApi = vi.hoisted(() => ({ openExternal: vi.fn() }));
const copyText = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", () => ({ authApi, settingsApi }));
vi.mock("@/lib/clipboard", () => ({ copyText }));

import { useManagedAuth } from "@/components/providers/forms/hooks/useManagedAuth";

const signedOut = {
  provider: "github_copilot",
  authenticated: false,
  default_account_id: null,
  accounts: [],
};
const signedIn = {
  provider: "github_copilot",
  authenticated: true,
  default_account_id: "acc-1",
  accounts: [{ id: "acc-1", login: "octo" }],
};
const deviceCode = {
  device_code: "dev-123",
  user_code: "ABCD-1234",
  verification_uri: "https://github.com/login/device",
  expires_in: 900,
  interval: 5,
};

function setup() {
  const client = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(() => useManagedAuth("github_copilot", "github.com"), {
    wrapper,
  });
}

describe("useManagedAuth (INFRA-12)", () => {
  beforeEach(() => {
    Object.values(authApi).forEach((fn) => fn.mockReset());
    settingsApi.openExternal.mockReset();
    copyText.mockReset();
    authApi.authGetStatus.mockResolvedValue(signedOut);
    authApi.authStartLogin.mockResolvedValue(deviceCode);
  });

  it("device flow: copies the code, opens the browser, and finishes when an account appears", async () => {
    authApi.authPollForAccount.mockResolvedValue({ id: "acc-1" });
    const { result, unmount } = setup();
    await waitFor(() => expect(result.current.isLoadingStatus).toBe(false));
    expect(result.current.isAuthenticated).toBe(false);

    authApi.authGetStatus.mockResolvedValue(signedIn);
    act(() => result.current.startAuth());

    await waitFor(() => expect(result.current.isAuthenticated).toBe(true));
    expect(copyText).toHaveBeenCalledWith("ABCD-1234");
    expect(settingsApi.openExternal).toHaveBeenCalledWith(
      deviceCode.verification_uri,
    );
    expect(authApi.authStartLogin).toHaveBeenCalledWith(
      "github_copilot",
      "github.com",
    );
    expect(authApi.authPollForAccount).toHaveBeenCalledWith(
      "github_copilot",
      "dev-123",
      "github.com",
    );
    expect(result.current.pollingState).toBe("idle");
    expect(result.current.deviceCode).toBeNull();
    expect(result.current.accounts).toHaveLength(1);
    unmount();
  });

  it("keeps polling on authorization_pending and cancel resets the flow", async () => {
    authApi.authPollForAccount.mockRejectedValue(
      new Error("authorization_pending"),
    );
    const { result, unmount } = setup();
    await waitFor(() => expect(result.current.isLoadingStatus).toBe(false));

    act(() => result.current.startAuth());
    await waitFor(() => expect(authApi.authPollForAccount).toHaveBeenCalled());
    expect(result.current.isPolling).toBe(true);
    expect(result.current.deviceCode?.user_code).toBe("ABCD-1234");
    expect(result.current.error).toBeNull();

    act(() => result.current.cancelAuth());
    expect(result.current.pollingState).toBe("idle");
    expect(result.current.deviceCode).toBeNull();
    unmount();
  });

  it("stops with an error on a real poll failure", async () => {
    authApi.authPollForAccount.mockRejectedValue(new Error("access_denied"));
    const { result, unmount } = setup();
    await waitFor(() => expect(result.current.isLoadingStatus).toBe(false));

    act(() => result.current.startAuth());
    await waitFor(() => expect(result.current.pollingState).toBe("error"));
    expect(result.current.error).toBe("access_denied");
    unmount();
  });

  it("reports a failed login start", async () => {
    authApi.authStartLogin.mockRejectedValue(new Error("network down"));
    const { result } = setup();
    await waitFor(() => expect(result.current.isLoadingStatus).toBe(false));

    act(() => result.current.startAuth());
    await waitFor(() => expect(result.current.error).toBe("network down"));
    expect(result.current.pollingState).toBe("error");
  });

  it("logout clears the status immediately; account mutations refetch", async () => {
    authApi.authGetStatus.mockResolvedValue(signedIn);
    authApi.authLogout.mockResolvedValue(undefined);
    authApi.authRemoveAccount.mockResolvedValue(undefined);
    authApi.authSetDefaultAccount.mockResolvedValue(undefined);
    const { result } = setup();
    await waitFor(() => expect(result.current.isAuthenticated).toBe(true));

    act(() => result.current.setDefaultAccount("acc-1"));
    await waitFor(() =>
      expect(authApi.authSetDefaultAccount).toHaveBeenCalledWith(
        "github_copilot",
        "acc-1",
      ),
    );

    authApi.authGetStatus.mockResolvedValue(signedOut);
    act(() => result.current.logout());
    await waitFor(() => expect(result.current.isAuthenticated).toBe(false));
    expect(result.current.accounts).toEqual([]);

    act(() => result.current.removeAccount("acc-1"));
    await waitFor(() =>
      expect(authApi.authRemoveAccount).toHaveBeenCalledWith(
        "github_copilot",
        "acc-1",
      ),
    );
  });

  it("clears the polling timers on unmount", async () => {
    authApi.authPollForAccount.mockRejectedValue(
      new Error("authorization_pending"),
    );
    const clearIntervalSpy = vi.spyOn(globalThis, "clearInterval");
    const { result, unmount } = setup();
    await waitFor(() => expect(result.current.isLoadingStatus).toBe(false));
    act(() => result.current.startAuth());
    await waitFor(() => expect(result.current.isPolling).toBe(true));

    unmount();
    expect(clearIntervalSpy).toHaveBeenCalled();
    clearIntervalSpy.mockRestore();
  });
});
