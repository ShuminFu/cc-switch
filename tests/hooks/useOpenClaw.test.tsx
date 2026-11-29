import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  openclawKeys,
  useOpenClawAgentsDefaults,
  useOpenClawDefaultModel,
  useOpenClawEnv,
  useOpenClawHealth,
  useOpenClawLiveProviderIds,
  useOpenClawTools,
  useSaveOpenClawAgentsDefaults,
  useSaveOpenClawEnv,
  useSaveOpenClawTools,
} from "@/hooks/useOpenClaw";
import type {
  OpenClawAgentsDefaults,
  OpenClawEnvConfig,
  OpenClawToolsConfig,
} from "@/types";
import { createQueryWrapper } from "../utils/queryWrapper";

const openclawApi = vi.hoisted(() => ({
  getDefaultModel: vi.fn(),
  getEnv: vi.fn(),
  getTools: vi.fn(),
  getAgentsDefaults: vi.fn(),
  scanHealth: vi.fn(),
  setEnv: vi.fn(),
  setTools: vi.fn(),
  setAgentsDefaults: vi.fn(),
}));
const providersApi = vi.hoisted(() => ({
  getOpenClawLiveProviderIds: vi.fn(),
}));

vi.mock("@/lib/api/openclaw", () => ({ openclawApi }));
vi.mock("@/lib/api/providers", () => ({ providersApi }));

describe("useOpenClaw hooks", () => {
  beforeEach(() => {
    Object.values(openclawApi).forEach((fn) => fn.mockReset());
    providersApi.getOpenClawLiveProviderIds.mockReset();
  });

  it("does not query live ids or health while disabled", async () => {
    const { wrapper } = createQueryWrapper();
    renderHook(() => useOpenClawLiveProviderIds(false), { wrapper });
    renderHook(() => useOpenClawDefaultModel(false), { wrapper });
    renderHook(() => useOpenClawHealth(false), { wrapper });
    await new Promise((r) => setTimeout(r, 0));
    expect(providersApi.getOpenClawLiveProviderIds).not.toHaveBeenCalled();
    expect(openclawApi.getDefaultModel).not.toHaveBeenCalled();
    expect(openclawApi.scanHealth).not.toHaveBeenCalled();
  });

  it("loads every config section when enabled", async () => {
    providersApi.getOpenClawLiveProviderIds.mockResolvedValue(["a"]);
    openclawApi.getDefaultModel.mockResolvedValue({ primary: "a/m" });
    openclawApi.getEnv.mockResolvedValue({ vars: { A: "1" } });
    openclawApi.getTools.mockResolvedValue({ profile: "coding" });
    openclawApi.getAgentsDefaults.mockResolvedValue(null);
    openclawApi.scanHealth.mockResolvedValue([]);
    const { wrapper } = createQueryWrapper();

    const ids = renderHook(() => useOpenClawLiveProviderIds(true), {
      wrapper,
    });
    const model = renderHook(() => useOpenClawDefaultModel(true), { wrapper });
    const env = renderHook(() => useOpenClawEnv(), { wrapper });
    const tools = renderHook(() => useOpenClawTools(), { wrapper });
    const defaults = renderHook(() => useOpenClawAgentsDefaults(), {
      wrapper,
    });
    const health = renderHook(() => useOpenClawHealth(true), { wrapper });

    await waitFor(() => expect(ids.result.current.data).toEqual(["a"]));
    await waitFor(() =>
      expect(model.result.current.data).toEqual({ primary: "a/m" }),
    );
    await waitFor(() =>
      expect(env.result.current.data).toEqual({ vars: { A: "1" } }),
    );
    await waitFor(() =>
      expect(tools.result.current.data).toEqual({ profile: "coding" }),
    );
    await waitFor(() => expect(defaults.result.current.isSuccess).toBe(true));
    await waitFor(() => expect(health.result.current.data).toEqual([]));
  });

  it("invalidates the matching caches after each save", async () => {
    openclawApi.setEnv.mockResolvedValue(undefined);
    openclawApi.setTools.mockResolvedValue(undefined);
    openclawApi.setAgentsDefaults.mockResolvedValue(undefined);
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const keys = () =>
      invalidate.mock.calls.map(
        (call) => (call[0] as { queryKey: unknown }).queryKey,
      );

    const env = renderHook(() => useSaveOpenClawEnv(), { wrapper });
    await act(() =>
      env.result.current.mutateAsync({ A: "1" } as OpenClawEnvConfig),
    );
    expect(keys()).toEqual([openclawKeys.env, openclawKeys.health]);

    invalidate.mockClear();
    const tools = renderHook(() => useSaveOpenClawTools(), { wrapper });
    await act(() =>
      tools.result.current.mutateAsync({
        profile: "full",
      } as OpenClawToolsConfig),
    );
    expect(keys()).toEqual([openclawKeys.tools, openclawKeys.health]);

    invalidate.mockClear();
    const defaults = renderHook(() => useSaveOpenClawAgentsDefaults(), {
      wrapper,
    });
    await act(() =>
      defaults.result.current.mutateAsync({} as OpenClawAgentsDefaults),
    );
    expect(keys()).toEqual([
      openclawKeys.agentsDefaults,
      openclawKeys.defaultModel,
      openclawKeys.health,
    ]);
    expect(openclawApi.setAgentsDefaults).toHaveBeenCalledWith({});
  });
});
