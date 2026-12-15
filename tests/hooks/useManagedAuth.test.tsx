import {
  act,
  cleanup,
  fireEvent,
  render,
  renderHook,
  screen,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
  type MockInstance,
} from "vitest";
import { useManagedAuth } from "@/components/providers/forms/hooks/useManagedAuth";
import { CodexOAuthSection } from "@/components/providers/forms/CodexOAuthSection";
import { CopilotAuthSection } from "@/components/providers/forms/CopilotAuthSection";
import {
  authApi,
  settingsApi,
  type ManagedAuthAccount,
  type ManagedAuthDeviceCodeResponse,
} from "@/lib/api";
import { copyText } from "@/lib/clipboard";

/**
 * CCS-243: device-code login must not start duplicate or orphaned polls.
 */

vi.mock("@/lib/clipboard", () => ({ copyText: vi.fn() }));

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const deviceCode = (
  name: string,
  overrides: Partial<ManagedAuthDeviceCodeResponse> = {},
): ManagedAuthDeviceCodeResponse => ({
  provider: "github_copilot",
  device_code: `device-${name}`,
  user_code: `CODE-${name}`,
  verification_uri: `https://github.com/login/device?${name}`,
  expires_in: 900,
  interval: 5,
  ...overrides,
});

// max(interval + 3, 8) seconds for interval = 5
const POLL_INTERVAL_MS = 8000;

const account: ManagedAuthAccount = {
  id: "acc-1",
  provider: "github_copilot",
  login: "octocat",
  avatar_url: null,
  authenticated_at: 1,
  is_default: true,
  github_domain: "github.com",
};

const pendingError = () => new Error("authorization_pending");

let startLogin: MockInstance<typeof authApi.authStartLogin>;
let poll: MockInstance<typeof authApi.authPollForAccount>;
let openExternal: MockInstance<typeof settingsApi.openExternal>;

function createClient() {
  // gcTime Infinity: React Query schedules no garbage-collection timers.
  return new QueryClient({
    defaultOptions: {
      queries: { retry: false, gcTime: Infinity },
      mutations: { gcTime: Infinity },
    },
  });
}

/** Run promise callbacks and zero-delay timers without moving the clock. */
async function settle() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
}

// Timers that exist before any login starts: React Query's staleTime timer
// for the loaded status query. hookTimers() counts only the login timers.
let baselineTimers = 0;
const hookTimers = () => vi.getTimerCount() - baselineTimers;

async function renderAuth() {
  const client = createClient();
  const view = renderHook(() => useManagedAuth("github_copilot"), {
    wrapper: ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    ),
  });
  await settle();
  baselineTimers = vi.getTimerCount();
  return view;
}

async function advance(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

beforeEach(() => {
  vi.useFakeTimers({
    toFake: [
      "setTimeout",
      "clearTimeout",
      "setInterval",
      "clearInterval",
      "Date",
    ],
  });
  vi.spyOn(authApi, "authGetStatus").mockResolvedValue({
    provider: "github_copilot",
    authenticated: false,
    default_account_id: null,
    accounts: [],
  });
  startLogin = vi.spyOn(authApi, "authStartLogin");
  poll = vi
    .spyOn(authApi, "authPollForAccount")
    .mockRejectedValue(pendingError());
  openExternal = vi
    .spyOn(settingsApi, "openExternal")
    .mockResolvedValue(undefined);
  vi.mocked(copyText).mockResolvedValue(undefined);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("useManagedAuth device-code polling (CCS-243)", () => {
  it("keeps one poll loop and one browser open when login starts twice", async () => {
    const first = deferred<ManagedAuthDeviceCodeResponse>();
    const second = deferred<ManagedAuthDeviceCodeResponse>();
    startLogin
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);
    const { result } = await renderAuth();

    act(() => result.current.startAuth());
    act(() => result.current.startAuth());
    await settle();
    expect(startLogin).toHaveBeenCalledTimes(2);

    first.resolve(deviceCode("first"));
    second.resolve(deviceCode("second"));
    await settle();

    expect(openExternal).toHaveBeenCalledTimes(1);
    expect(openExternal).toHaveBeenCalledWith(
      "https://github.com/login/device?second",
    );
    expect(copyText).toHaveBeenCalledTimes(1);
    expect(copyText).toHaveBeenCalledWith("CODE-second");
    expect(result.current.deviceCode?.user_code).toBe("CODE-second");
    // One poll timer and one expiry timer.
    expect(hookTimers()).toBe(2);
    expect(poll).toHaveBeenCalledTimes(1);

    await advance(POLL_INTERVAL_MS);
    expect(poll).toHaveBeenCalledTimes(2);
    expect(poll.mock.calls.map(([, code]) => code)).toEqual([
      "device-second",
      "device-second",
    ]);
    expect(hookTimers()).toBe(2);
  });

  it("leaves no timers after a successful poll, even after a double start", async () => {
    let authorized = false;
    poll.mockImplementation(async () => {
      if (authorized) return account;
      throw pendingError();
    });
    startLogin
      .mockResolvedValueOnce(deviceCode("first"))
      .mockResolvedValueOnce(deviceCode("second"));
    const { result } = await renderAuth();

    act(() => result.current.startAuth());
    act(() => result.current.startAuth());
    await settle();
    expect(result.current.pollingState).toBe("polling");

    authorized = true;
    await advance(POLL_INTERVAL_MS);

    expect(result.current.pollingState).toBe("idle");
    expect(result.current.deviceCode).toBeNull();
    expect(hookTimers()).toBe(0);
    // Once the status query's staleTime timer has fired, nothing is left.
    await advance(31_000);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("does not open the browser or poll when unmounted before login starts", async () => {
    const pending = deferred<ManagedAuthDeviceCodeResponse>();
    startLogin.mockReturnValueOnce(pending.promise);
    const { result, unmount } = await renderAuth();

    act(() => result.current.startAuth());
    await settle();
    unmount();

    pending.resolve(deviceCode("late"));
    await settle();

    expect(copyText).not.toHaveBeenCalled();
    expect(openExternal).not.toHaveBeenCalled();
    expect(poll).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("does not open the browser or poll when cancelled before login starts", async () => {
    const pending = deferred<ManagedAuthDeviceCodeResponse>();
    startLogin.mockReturnValueOnce(pending.promise);
    const { result } = await renderAuth();

    act(() => result.current.startAuth());
    await settle();
    act(() => result.current.cancelAuth());

    pending.resolve(deviceCode("late"));
    await settle();

    expect(openExternal).not.toHaveBeenCalled();
    expect(poll).not.toHaveBeenCalled();
    expect(hookTimers()).toBe(0);
    expect(result.current.pollingState).toBe("idle");
    expect(result.current.deviceCode).toBeNull();
  });

  it("adds 5 seconds to the poll interval after slow_down", async () => {
    startLogin.mockResolvedValueOnce(deviceCode("slow"));
    poll.mockRejectedValueOnce(new Error("slow_down"));
    const { result } = await renderAuth();

    act(() => result.current.startAuth());
    await settle();
    expect(poll).toHaveBeenCalledTimes(1);

    await advance(POLL_INTERVAL_MS);
    expect(poll).toHaveBeenCalledTimes(1);
    await advance(5000);
    expect(poll).toHaveBeenCalledTimes(2);

    // The longer interval also applies to later polls.
    await advance(POLL_INTERVAL_MS + 4999);
    expect(poll).toHaveBeenCalledTimes(2);
    await advance(1);
    expect(poll).toHaveBeenCalledTimes(3);
  });

  it("stops polling when the code expires during a poll", async () => {
    const hanging = deferred<ManagedAuthAccount | null>();
    startLogin.mockResolvedValueOnce(deviceCode("exp", { expires_in: 20 }));
    poll
      .mockRejectedValueOnce(pendingError())
      .mockRejectedValueOnce(pendingError())
      .mockReturnValueOnce(hanging.promise);
    const { result } = await renderAuth();

    act(() => result.current.startAuth());
    await settle();
    await advance(2 * POLL_INTERVAL_MS);
    expect(poll).toHaveBeenCalledTimes(3);

    await advance(20_000 - 2 * POLL_INTERVAL_MS);
    expect(result.current.pollingState).toBe("error");
    expect(result.current.error).toBe("Device code expired. Please try again.");

    hanging.reject(pendingError());
    await settle();
    expect(hookTimers()).toBe(0);
    expect(result.current.pollingState).toBe("error");
  });
});

describe("login buttons while the login request is pending (CCS-243)", () => {
  function renderWithClient(ui: ReactNode) {
    return render(
      <QueryClientProvider client={createClient()}>{ui}</QueryClientProvider>,
    );
  }

  it.each([
    ["ChatGPT", () => <CodexOAuthSection />, /ChatGPT/],
    ["GitHub", () => <CopilotAuthSection />, /GitHub/],
  ])(
    "disables the %s login button until the request finishes",
    async (_name, renderSection, buttonName) => {
      const pending = deferred<ManagedAuthDeviceCodeResponse>();
      startLogin.mockReturnValueOnce(pending.promise);
      renderWithClient(renderSection());
      await settle();

      const button = screen.getByRole("button", { name: buttonName });
      expect(button).toBeEnabled();
      fireEvent.click(button);
      await settle();

      expect(button).toBeDisabled();
      fireEvent.click(button);
      await settle();
      expect(startLogin).toHaveBeenCalledTimes(1);
    },
  );
});
