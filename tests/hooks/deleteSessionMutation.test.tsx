import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useDeleteSessionMutation } from "@/lib/query/mutations";

const sessionsApi = vi.hoisted(() => ({ delete: vi.fn(async () => true) }));
const toastMocks = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));

vi.mock("@/lib/api", () => ({
  providersApi: {},
  sessionsApi,
  settingsApi: {},
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

function setup() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return renderHook(() => useDeleteSessionMutation(), { wrapper });
}

// P7-02 (CCS-070)
describe("useDeleteSessionMutation", () => {
  beforeEach(() => {
    toastMocks.success.mockReset();
    sessionsApi.delete.mockClear();
  });

  it("offers no Undo for a SQLite-backed session", async () => {
    const { result } = setup();
    await act(async () => {
      await result.current.mutateAsync({
        providerId: "opencode",
        sessionId: "ses_1",
        sourcePath: "sqlite:/tmp/opencode.db:ses_1",
      });
    });
    expect(toastMocks.success).toHaveBeenCalledTimes(1);
    expect(toastMocks.success.mock.calls[0]).toHaveLength(1);
  });

  it("offers Undo for a file-based session", async () => {
    const { result } = setup();
    await act(async () => {
      await result.current.mutateAsync({
        providerId: "claude",
        sessionId: "abc",
        sourcePath: "/home/u/.claude/projects/p/abc.jsonl",
      });
    });
    const options = toastMocks.success.mock.calls[0]?.[1] as {
      action?: { label: string };
    };
    expect(options?.action?.label).toBeTruthy();
  });
});
